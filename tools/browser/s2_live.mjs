#!/usr/bin/env node
// Browser checks of slice S2 (live updates). It puts the Rust page and the old page in front of
// one Python oracle, runs the same steps on both and compares what the rows of
// `docs/rust-rewrite/frontend/parity-checklist.md` name: B-14, B-16, G-06, H-04 and H-06 to H-12.
// The checks that no table row names have the id of their feature: F-040 for the heartbeat and the
// replay behind the last event id, and F-042 for the poll that stays while a stream is open.
//
// Both pages reach the oracle through a proxy, and both proxies read the port of the oracle from
// one object. A restart of the oracle changes that port, so the pages do not notice a new address.
//
// Usage:
//   node tools/browser/s2_live.mjs [--engine chromium|webkit|chromium,webkit] [--only a,b]
//
// The sections are start, events, gap, tabs, heartbeat, replay, evicted, blocked, seen, polling,
// sign-in, restart and offline. Prerequisites are in `tools/ui-dev/README.md`.

import { execFile } from "node:child_process";
import http from "node:http";
import path from "node:path";
import { promisify } from "node:util";

import { allowNoise, loadPlaywright, makeShell, openPage, renderCurrentPage, skipWithoutOracle, sleep, startOracle, startProxy, wasmManifest } from "../ui-dev/lib.mjs";

// The Python oracle is the backend of this script or its reference. Without it the script says so
// and exits with status 0.
skipWithoutOracle();

// K-02: the console lines that this script provokes on purpose. Each pattern names a failure that
// a section injects, and the line of a failed request is named with its route (`@ <path>`), so the
// failure of any other request stays a finding. A line that no pattern names is listed at the end
// and counts as a finding.
// A task of `createTask` has `auto_resubmit_timeout: 120`, so the page submits it by itself when the
// countdown ends, long after the section that made it. The answer is 409 when the task is closed
// already, and 502 while a section has stopped the server.
allowNoise(/^Failed to load resource: the server responded with a status of 502 \(Bad Gateway\) @ \/(?:api\/[^ ]+|static\/lottie\/sprout\.json)$/, "a section stops the server, and the proxy in front of it answers 502 to each request of the page");
allowNoise(/^Failed to load resource: the server responded with a status of (?:401|500) \((?:Unauthorized|Internal Server Error)\) @ \/api\/tasks$/, "the polling and sign-in sections make the list route answer 500 and 401");
allowNoise(/^Failed to load resource: the server responded with a status of 503 \(Service Unavailable\) @ \/api\/events(?:\?last_event_id=\d+)?$/, "the sections that refuse the event stream make the server answer 503");
allowNoise(/^Failed to load resource: the server responded with a status of 409 \(Conflict\) @ \/api\/tasks\/[^/ ]+\/submit$/, "the countdown of a task ends, and the page submits it after the task was closed already");
allowNoise(/^Failed to load resource: (?:net::ERR_[A-Z_]+|The network connection was lost\.) @ \/api\/events(?:\?last_event_id=\d+)?$/, "a section cuts the event stream or aborts the request for it");
allowNoise(/^(?:open-config-file info|network-base-url-status) fetch failed: (?:Failed to fetch|Load failed|NetworkError when attempting to fetch resource\.)$/, "the page asks for its settings while a section stops the server, and the request fails at the network");
allowNoise(/^Blocked call to navigator\.vibrate because user hasn't tapped on the frame or any embedded frame yet: https:\/\/www\.chromestatus\.com\/feature\/\d+\.$/, "the page vibrates for a new task, and Chromium blocks the call because nobody tapped the page");
allowNoise(/^Config load failed: the answer is not the JSON that was expected: EOF while parsing a value at line \d+ column \d+$/, "a section answers the config route with an empty body, which is not the JSON that the page expects");
allowNoise(/^Sprout animation data failed to load: (?:HTTP (?:401|500|502|503)|the request to \/static\/lottie\/sprout\.json failed: (?:Failed to fetch|Load failed|NetworkError when attempting to fetch resource\.))$/, "a section makes the server fail, and the request for the animation of the empty page fails with it");
allowNoise(/^\[JavaScript Error: "Firefox can.t establish a connection to the server at http:\/\/127\.0\.0\.1:\d+\/api\/events/, "Firefox logs this line when a section stops the server and the event stream ends");
allowNoise(/^\[JavaScript Warning: "Autoplay is only allowed when approved by the user, the site is activated by the user, or media is muted\."\]$/, "the page plays the sound of a new task, and Firefox warns when a page that nobody touched plays audio");

const run = promisify(execFile);
const args = process.argv.slice(2);
const option = (name, fallback) => {
  const at = args.indexOf(name);
  return at >= 0 ? args[at + 1] : fallback;
};
const engines = option("--engine", "chromium,webkit").split(",");
const only = option("--only", "").split(",").filter(Boolean);

const WORK = process.env.AIIA_BROWSER_WORK || "/private/tmp/aiia-ui-s2-live";
const TOLERANCE_MS = 450;
const TOAST_TEXT = "The config file changed. Refresh the page to see the latest content.";

const results = [];
const check = (engine, row, name, pass, detail = "") => {
  results.push({ engine, row, name, pass: Boolean(pass), detail });
  console.log(`[${engine}] ${row} ${pass ? "pass" : "FAIL"}  ${name}${detail ? `  (${detail})` : ""}`);
};

// Runs in every page before its own scripts. It keeps the history of the status pill and of the
// toast, because both are short lived.
function watchScript() {
  const pills = [];
  const toasts = [];
  window.__pills = pills;
  window.__toasts = toasts;
  let lastPill = null;
  let lastShown = false;
  setInterval(() => {
    const pill = document.getElementById("sse-status-indicator");
    const state = pill ? pill.getAttribute("data-sse-state") : null;
    if (state !== lastPill) {
      pills.push({ t: Date.now(), state });
      lastPill = state;
    }
    const toast = document.getElementById("_aiia-toast");
    const shown = Boolean(toast) && Number.parseFloat(toast.style.opacity || "0") > 0.5;
    if (shown && !lastShown) toasts.push({ t: Date.now(), text: toast.textContent });
    lastShown = shown;
  }, 25);
}

async function waitFor(read, { timeoutMs = 10000, stepMs = 50 } = {}) {
  const until = Date.now() + timeoutMs;
  for (;;) {
    const value = await read();
    if (value) return value;
    if (Date.now() > until) return null;
    await sleep(stepMs);
  }
}

const pillOf = (page) => page.evaluate(() => document.getElementById("sse-status-indicator")?.getAttribute("data-sse-state") ?? null).catch(() => null);
const bothConnected = (a, b) => async () => (await pillOf(a.page)) === "connected" && (await pillOf(b.page)) === "connected";
const watched = (page) => page.evaluate(() => ({ pills: window.__pills, toasts: window.__toasts }));
const gaps = (times) => times.slice(1).map((time, at) => time - times[at]);
const near = (a, b, tolerance = TOLERANCE_MS) => Math.abs(a - b) <= tolerance;
const nearAll = (a, b, tolerance = TOLERANCE_MS) => a.length === b.length && a.every((value, at) => near(value, b[at], tolerance));
const sequence = (history) => history.map((entry) => entry.state).filter((state, at, all) => state && state !== all[at - 1]);

// The oracle and the two proxies in front of it. `fresh` serves the Rust page, `old` the old one.
async function startPair(rendered) {
  const manifest = wasmManifest();
  const options = { work: WORK, prompt: "# First", options: "A|||B" };
  const pair = { options, manifest, version: manifest.version };
  pair.oracle = await startOracle(options);
  pair.backend = { port: pair.oracle.port };
  pair.fresh = await startProxy(pair.backend, { serveProduct: true });
  pair.old = await startProxy(pair.backend);
  await pair.oracle.render("en");
  pair.rendered = rendered || (await renderCurrentPage("en"));
  pair.fresh.state.shells.set("auto", makeShell(pair.rendered.html, pair.rendered.csp, manifest.version));
  pair.api = async (method, route, body) => {
    const response = await fetch(`http://127.0.0.1:${pair.backend.port}${route}`, {
      method,
      headers: body ? { "content-type": "application/json" } : {},
      body: body ? JSON.stringify(body) : undefined,
    });
    return { status: response.status, json: await response.json().catch(() => null) };
  };
  pair.createTask = (id) =>
    pair.api("POST", "/api/tasks", {
      task_id: id,
      prompt: `# ${id}`,
      predefined_options: ["A", "B"],
      predefined_options_defaults: [true, false],
      auto_resubmit_timeout: 120,
      header_label: id,
    });
  pair.kill = async () => {
    pair.oracle.stop();
    const port = pair.backend.port;
    for (let attempt = 0; attempt < 40; attempt += 1) {
      await sleep(150);
      try {
        await fetch(`http://127.0.0.1:${port}/api/health`);
      } catch {
        return;
      }
    }
    await run("sh", ["-c", `lsof -ti tcp:${port} -sTCP:LISTEN | xargs kill -9`]);
  };
  pair.start = async () => {
    pair.oracle = await startOracle(options);
    pair.backend.port = pair.oracle.port;
  };
  pair.stop = () => {
    pair.fresh.close();
    pair.old.close();
    pair.oracle.stop();
  };
  return pair;
}

// Every request and response of a context, with the time and the proxy it went through.
function record(context, pair) {
  const rec = { requests: [], responses: [], navigations: 0 };
  const site = (url) => (url.startsWith(pair.fresh.base) ? "fresh" : url.startsWith(pair.old.base) ? "old" : "other");
  context.on("request", (request) => {
    const url = new URL(request.url());
    const entry = { t: Date.now(), site: site(request.url()), method: request.method(), path: url.pathname, search: url.search, headers: request.headers() };
    rec.requests.push(entry);
    // The headers that the network layer adds (the cache mode becomes `cache-control`) come only
    // with `allHeaders`, and a little later.
    request.allHeaders().then(
      (all) => {
        entry.headers = all;
      },
      () => {},
    );
  });
  context.on("response", (response) => {
    const url = new URL(response.url());
    rec.responses.push({ t: Date.now(), site: site(response.url()), path: url.pathname, status: response.status() });
  });
  rec.of = (which, route, { from = 0, method } = {}) =>
    rec.requests.filter((item) => item.site === which && item.path === route && item.t >= from && (!method || item.method === method));
  return rec;
}

// The old page registers a service worker. In WebKit the requests that it makes do not pass the
// routes of a context, so a page of the old kind would read a list that a route had refused and
// the comparison would fail for that reason. Nothing in this script needs the worker.
async function newContext(env, extra = {}) {
  const context = await env.browser.newContext({ viewport: { width: 1280, height: 900 }, locale: "en-US", serviceWorkers: "block", ...extra });
  await context.addInitScript(watchScript);
  return context;
}

async function openBoth(context, pair) {
  const fresh = await openPage(context, `${pair.fresh.base}/`);
  await sleep(1200);
  const old = await openPage(context, `${pair.old.base}/`, { waitStarted: false });
  await sleep(1200);
  return { fresh, old };
}

async function start(env) {
  const { pair, engine } = env;
  const context = await newContext(env);
  const rec = record(context, pair);
  try {
    const both = await openBoth(context, pair);
    const up = await waitFor(bothConnected(both.fresh, both.old), { timeoutMs: 8000 });
    check(engine, "S2-start", "both pages show connected", up);
    // The notification manager of S8 registers its service worker, as the old page does, and the
    // context blocks workers (see `newContext`). The engine warns about each registration it blocks.
    // That warning is the sign that the registration was tried, and it is not noise of the page.
    const workerBlocked = (entry) => /^Service Worker registration blocked/.test(entry.text);
    const noise = both.fresh.logs.console.filter((entry) => ["error", "warning"].includes(entry.type) && !workerBlocked(entry));
    const refused = rec.responses.filter((item) => item.site === "fresh" && item.status >= 400);
    check(engine, "S2-start", "the Rust page starts without console noise", noise.length === 0 && both.fresh.logs.errors.length === 0, JSON.stringify({ noise, failed: both.fresh.logs.failed, refused }));
    // Both pages ask for the prompts more than once: the list code and the settings dialog each
    // read them, and the old page asks a third time for its reply settings. Where the later reads
    // fall among the others depends on the speed of the engine. So the order is compared without
    // the prompts: the config first, then the first list read. The prompts are counted apart: the
    // Rust page asks two or three times, and the first read comes before the first list read. The
    // old page asks at least twice. The list reads up to the first second after the stream was
    // asked for are the first list, the poll at once, and the read after the stream opened. The window follows the stream and not the clock, because a busy machine can hold the
    // answer of the config for more than a second, and the list waits for it.
    const mine = new Set(["/api/config", "/api/get-feedback-prompts", "/api/tasks", "/api/events"]);
    const firstApi = (site) => {
      const own = rec.requests.filter((item) => item.site === site && mine.has(item.path));
      const stream = own.find((item) => item.path === "/api/events");
      const until = stream ? stream.t + 1000 : own[0].t + 1500;
      return own.filter((item) => item.t <= until).map((item) => ({ name: item.path.replace("/api/", ""), at: Math.round(item.t - own[0].t) }));
    };
    const early = { fresh: firstApi("fresh"), old: firstApi("old") };
    const fresh = early.fresh.map((entry) => entry.name);
    const old = early.old.map((entry) => entry.name);
    const count = (list, name) => list.filter((entry) => entry === name).length;
    const spine = (list) => JSON.stringify(list.filter((name) => name !== "get-feedback-prompts").slice(0, 2));
    const same =
      spine(fresh) === '["config","tasks"]' &&
      spine(old) === '["config","tasks"]' &&
      count(fresh, "tasks") === 3 &&
      count(old, "tasks") === 3 &&
      count(fresh, "events") === 1 &&
      count(old, "events") === 1 &&
      count(fresh, "get-feedback-prompts") >= 2 &&
      count(fresh, "get-feedback-prompts") <= 3 &&
      count(old, "get-feedback-prompts") >= 2 &&
      fresh.indexOf("get-feedback-prompts") < fresh.indexOf("tasks");
    const answered = (site) => {
      const asked = rec.requests.find((item) => item.site === site && item.path === "/api/config");
      const got = rec.responses.find((item) => item.site === site && item.path === "/api/config");
      return asked && got ? got.t - asked.t : null;
    };
    check(engine, "S2-start", "the Rust page asks for the same API paths in the same order as the old page at the start", same, `rust ${JSON.stringify(fresh)} at ${JSON.stringify(early.fresh.map((entry) => entry.at))} ms, old ${JSON.stringify(old)} at ${JSON.stringify(early.old.map((entry) => entry.at))} ms, the config was answered after ${answered("fresh")} ms and ${answered("old")} ms`);
    check(engine, "H-08", "one stream request per page", rec.of("fresh", "/api/events").length === 1 && rec.of("old", "/api/events").length === 1, `rust ${rec.of("fresh", "/api/events").length} old ${rec.of("old", "/api/events").length}`);

    // The prompts answer names the config file. Both pages put the path into the field of the
    // settings dialog and drop the key that would translate it. The oracle says what the path is.
    const prompts = await pair.api("GET", "/api/get-feedback-prompts");
    const expected = prompts.json && prompts.json.meta ? prompts.json.meta.config_file : null;
    const field = (page) =>
      page.evaluate(() => {
        const el = document.getElementById("config-file-path");
        return el ? { value: el.value, key: el.getAttribute("data-i18n-value") } : null;
      });
    const fields = { fresh: await field(both.fresh.page), old: await field(both.old.page) };
    const filled = (view) => Boolean(view) && view.value === expected && view.key === null;
    check(engine, "S2-start", "the prompts answer fills the config path field and drops its translation key", Boolean(expected) && filled(fields.fresh) && filled(fields.old), JSON.stringify({ expected, fresh: fields.fresh, old: fields.old }));

    // The requests of this slice leave with the same headers as the ones of the old page.
    const seen = ["accept", "accept-language", "cache-control", "pragma"];
    const headersOf = (site, route) => {
      const first = rec.requests.find((item) => item.site === site && item.path === route && item.method === "GET");
      return first ? Object.fromEntries(seen.map((name) => [name, first.headers[name] ?? null])) : null;
    };
    const routes = ["/api/config", "/api/get-feedback-prompts", "/api/tasks"];
    const headers = routes.map((route) => ({ route, fresh: headersOf("fresh", route), old: headersOf("old", route) }));
    check(engine, "A-03", "the config, prompts and list requests carry the same headers as the old page", headers.every((entry) => entry.fresh && entry.old && JSON.stringify(entry.fresh) === JSON.stringify(entry.old)), JSON.stringify(headers));
  } finally {
    await context.close();
  }
}

// H-07 for the task and the config events, and G-06.
async function events(env) {
  const { pair, engine } = env;
  const context = await newContext(env);
  const rec = record(context, pair);
  try {
    const both = await openBoth(context, pair);
    await waitFor(bothConnected(both.fresh, both.old), { timeoutMs: 8000 });
    await sleep(1500);

    const before = Date.now();
    await pair.createTask(`ev-${before}`);
    const answered = Date.now();
    await sleep(1500);
    const delays = {};
    for (const site of ["fresh", "old"]) {
      const reads = rec.of(site, "/api/tasks", { from: before, method: "GET" });
      delays[site] = { first: reads.length ? reads[0].t - answered : null, count: reads.length };
    }
    const inRange = (value) => value !== null && value >= -150 && value <= TOLERANCE_MS;
    check(engine, "H-07", "a task event makes one list read after about 80 ms", inRange(delays.fresh.first) && delays.fresh.count === 1 && delays.old.count === 1, JSON.stringify(delays));

    const armed = async (page, site) =>
      site === "fresh"
        ? page.evaluate(async (url) => (await import(url)).suppress_config_echo(5000), `/static/js/wasm/app.js?v=${pair.version}`)
        : page.evaluate(() => window.suppressLocalConfigChangedEcho(5000));

    let level = 80;
    const change = async () => {
      level += 1;
      await pair.api("POST", "/api/update-feedback-config", { frontend_countdown: level });
    };
    const toastsOf = async () => ({ fresh: (await watched(both.fresh.page)).toasts, old: (await watched(both.old.page)).toasts });

    // G-06 first part: this page saved the config, so the echo shows no toast for 5 s.
    const t0 = Date.now();
    const armedFresh = await armed(both.fresh.page, "fresh");
    await armed(both.old.page, "old");
    await change();
    await sleep(3500);
    let toasts = await toastsOf();
    const quiet = (list) => list.filter((entry) => entry.t >= t0).length === 0;
    check(engine, "G-06", "no toast within 5 s of the own save", armedFresh === true && quiet(toasts.fresh) && quiet(toasts.old), `rust ${toasts.fresh.length} old ${toasts.old.length}`);

    // The window ends 5 s after it was armed. A change after that is another client's.
    await sleep(Math.max(0, 5600 - (Date.now() - t0)));
    const t1 = Date.now();
    await change();
    const shown = await waitFor(async () => {
      const now = await toastsOf();
      return now.fresh.some((entry) => entry.t >= t1) && now.old.some((entry) => entry.t >= t1) ? now : null;
    }, { timeoutMs: 6000 });
    toasts = shown || (await toastsOf());
    const texts = { fresh: toasts.fresh.filter((entry) => entry.t >= t1).map((entry) => entry.text), old: toasts.old.filter((entry) => entry.t >= t1).map((entry) => entry.text) };
    check(engine, "G-06", "a change of another client shows the toast", Boolean(shown), JSON.stringify(texts));
    check(engine, "H-07", "a config event shows the toast with the hint", texts.fresh[0] === TOAST_TEXT && texts.old[0] === TOAST_TEXT, JSON.stringify(texts));
  } finally {
    await context.close();
  }
}

// H-07 for the gap warning. The first stream of each page is a short one that holds the warning.
async function gap(env) {
  const { pair, engine } = env;
  const context = await newContext(env);
  const rec = record(context, pair);
  const served = new Set();
  await context.route("**/api/events*", (route) => {
    const origin = new URL(route.request().url()).origin;
    if (served.has(origin)) return route.continue();
    served.add(origin);
    return route.fulfill({
      status: 200,
      headers: { "content-type": "text/event-stream", "cache-control": "no-store" },
      body: ': ok\n\nevent: gap_warning\ndata: {"reason":"history_evicted","after_id":3}\n\n',
    });
  });
  try {
    const both = await openBoth(context, pair);
    await waitFor(bothConnected(both.fresh, both.old), { timeoutMs: 8000 });
    const measure = (site) => {
      const open = rec.responses.find((item) => item.site === site && item.path === "/api/events");
      const reads = rec.requests.filter((item) => item.site === site && item.path === "/api/tasks" && open && item.t >= open.t - 20 && item.t <= open.t + 700);
      return { reads: reads.length, first: reads.length ? reads[0].t - open.t : null };
    };
    const seen = { fresh: measure("fresh"), old: measure("old") };
    // The read after the open and the read of the warning are two timers, and the browser may
    // deliver the warning before or after the first one fires. So the old page makes one read in
    // one engine and two in another. Both pages must read at once, and neither more than twice.
    const atOnce = (view) => view.reads >= 1 && view.reads <= 2 && view.first !== null && view.first < 100;
    check(engine, "H-07", "a gap warning makes a full list read at once, as in the old page", atOnce(seen.fresh) && atOnce(seen.old), JSON.stringify(seen));
  } finally {
    await context.close();
  }
}

// H-08 and H-09: two tabs, one stream, the messages between them, the handover when the leader
// closes with a word, and the takeover when it goes without one.
async function tabs(env) {
  const { pair, engine } = env;
  const outcome = {};
  for (const site of ["fresh", "old"]) {
    const context = await newContext(env);
    const rec = record(context, pair);
    try {
      const base = pair[site].base;
      const observer = await context.newPage();
      await observer.goto(`${base}/api/health`);
      await observer.evaluate(() => {
        window.__messages = [];
        window.__channel = new BroadcastChannel("aiia:sse:v1");
        window.__channel.onmessage = (event) => window.__messages.push({ t: Date.now(), data: event.data });
      });
      const first = await openPage(context, `${base}/`, { waitStarted: site === "fresh" });
      await sleep(2500);
      const second = await openPage(context, `${base}/`, { waitStarted: site === "fresh" });
      await sleep(2500);
      const streams = rec.of(site, "/api/events").length;
      const connected = [await pillOf(first.page), await pillOf(second.page)];
      const mark = Date.now();
      await first.page.close({ runBeforeUnload: true });
      const handed = await waitFor(async () => rec.of(site, "/api/events", { from: mark }).length >= 1 && (await pillOf(second.page)) === "connected", { timeoutMs: 9000 });
      const handoverMs = rec.of(site, "/api/events", { from: mark })[0]?.t - mark;
      const messages = await observer.evaluate(() => window.__messages);
      const kinds = [...new Set(messages.map((message) => message.data && message.data.kind))].sort();

      // A leader that goes without a word, as a crashed tab does, is noticed by the watchdog of
      // the others: 5 s without a beat makes it stale, the watchdog looks every 2.5 s, and the
      // election takes 160 ms. The tab that took over is the leader now, and a third tab joins it.
      const third = await openPage(context, `${base}/`, { waitStarted: site === "fresh" });
      await sleep(2500);
      const vanished = Date.now();
      await second.page.close();
      const taken = await waitFor(async () => rec.of(site, "/api/events", { from: vanished }).length >= 1 && (await pillOf(third.page)) === "connected", { timeoutMs: 15000 });
      const takeoverMs = rec.of(site, "/api/events", { from: vanished })[0]?.t - vanished;
      outcome[site] = { streams, connected, handed: Boolean(handed), handoverMs, kinds, count: messages.length, taken: Boolean(taken), takeoverMs };
    } finally {
      await context.close();
    }
  }
  const { fresh, old } = outcome;
  check(engine, "H-08", "two tabs make one stream request, and both show connected", fresh.streams === 1 && old.streams === 1 && fresh.connected.every((state) => state === "connected"), JSON.stringify({ fresh: fresh.streams, old: old.streams, pills: fresh.connected }));
  check(engine, "H-08", "closing the leader hands the stream to the other tab", fresh.handed && old.handed, `rust ${fresh.handoverMs} ms, old ${old.handoverMs} ms`);
  // The last beat came up to 2 s before the tab went, so the silence is 3 to 5 s old when the
  // leader turns stale, and the watchdog needs up to 2.5 s more to see it.
  const silent = (view) => view.taken && view.takeoverMs >= 2800 && view.takeoverMs <= 10500;
  check(engine, "H-08", "a leader that vanishes without a word is replaced after the 5 s of silence", silent(fresh) && silent(old), `rust ${fresh.takeoverMs} ms, old ${old.takeoverMs} ms`);
  check(engine, "H-09", "the channel carries the same message kinds", JSON.stringify(fresh.kinds) === JSON.stringify(old.kinds) && fresh.kinds.length > 0, `rust ${JSON.stringify(fresh.kinds)} (${fresh.count}), old ${JSON.stringify(old.kinds)} (${old.count})`);
}

// F-040: the server sends a heartbeat after 25 s without an event. The leader hands it to the
// other tabs over the channel, and neither tab reads the list because of it. F-042: the list is
// still read once more 30 s after the last read. Each page gets its own context and the two run
// together, so the wait is paid once.
async function heartbeat(env) {
  const { pair, engine } = env;
  const watch = async (site) => {
    const context = await newContext(env);
    const rec = record(context, pair);
    try {
      const base = pair[site].base;
      const observer = await context.newPage();
      await observer.goto(`${base}/api/health`);
      await observer.evaluate(() => {
        window.__messages = [];
        window.__channel = new BroadcastChannel("aiia:sse:v1");
        window.__channel.onmessage = (event) => window.__messages.push({ t: Date.now(), data: event.data });
      });
      await openPage(context, `${base}/`, { waitStarted: site === "fresh" });
      await sleep(1500);
      await openPage(context, `${base}/`, { waitStarted: site === "fresh" });
      const isBeat = (message) => message.data && message.data.kind === "event" && message.data.eventType === "heartbeat";
      const beat = await waitFor(async () => (await observer.evaluate(() => window.__messages)).find(isBeat) ?? null, { timeoutMs: 40000, stepMs: 500 });
      await sleep(1700);
      if (!beat) return { found: false };
      // A page with a stream still reads the list as a safety net, 30 s after a good read. Each
      // tab has its own poll, and the second tab started a little later than the first.
      const opened = rec.responses.find((item) => item.site === site && item.path === "/api/events" && item.status === 200);
      if (opened) await sleep(Math.max(0, opened.t + 40000 - Date.now()));
      const safety = opened ? rec.of(site, "/api/tasks", { from: opened.t + 6000, method: "GET" }).filter((item) => item.t <= opened.t + 40000).map((item) => Math.round(item.t - opened.t)) : [];
      let keys = null;
      try {
        keys = Object.keys(JSON.parse(beat.data.data)).sort();
      } catch {
        keys = null;
      }
      const reads = rec.of(site, "/api/tasks", { from: beat.t - 100, method: "GET" }).filter((item) => item.t <= beat.t + 1500).length;
      const streams = rec.of(site, "/api/events").length;
      return { found: true, keys, reads, streams, safety };
    } finally {
      await context.close();
    }
  };
  const [fresh, old] = await Promise.all([watch("fresh"), watch("old")]);
  const same = fresh.found && old.found && JSON.stringify(fresh.keys) === JSON.stringify(old.keys) && fresh.keys !== null && fresh.keys.length > 0;
  check(engine, "F-040", "the leader hands the heartbeat to the other tab with the same data fields", same, JSON.stringify({ fresh, old }));
  check(engine, "F-040", "no list read follows the heartbeat and one stream stays open", fresh.found && old.found && fresh.reads === 0 && old.reads === 0 && fresh.streams === 1 && old.streams === 1, JSON.stringify({ fresh, old }));
  const late = (list) => list.length >= 1 && list.every((value) => value > 27000);
  check(engine, "F-042", "with a stream the list is read once more about 30 s after the last read, as in the old page", fresh.found && old.found && late(fresh.safety) && late(old.safety) && fresh.safety.length === old.safety.length, JSON.stringify({ fresh: fresh.safety, old: old.safety }));
}

// A proxy between the page proxies and the oracle that ends the event streams without stopping
// the oracle, and can refuse new ones. A restart ends the streams too, but then the oracle forgets
// its event history and the numbers start again, so it cannot show a replay.
function startCutter(target) {
  const control = { refuse: false, open: new Set(), port: 0 };
  const server = http.createServer((req, res) => {
    const stream = new URL(req.url, "http://localhost").pathname === "/api/events";
    if (stream && control.refuse) {
      res.writeHead(503, { "content-type": "text/plain" });
      res.end("refused");
      return;
    }
    const proxied = http.request(
      { host: "127.0.0.1", port: target.port, method: req.method, path: req.url, headers: { ...req.headers, host: `127.0.0.1:${target.port}` } },
      (answer) => {
        res.writeHead(answer.statusCode, answer.headers);
        answer.pipe(res);
        if (stream) {
          const entry = { res, answer };
          control.open.add(entry);
          res.on("close", () => control.open.delete(entry));
        }
        answer.on("close", () => {
          if (!answer.complete) res.destroy();
        });
      },
    );
    proxied.on("error", () => {
      if (res.headersSent) {
        res.destroy();
        return;
      }
      res.writeHead(502);
      res.end();
    });
    req.pipe(proxied);
  });
  control.cut = () => {
    for (const entry of control.open) {
      entry.res.destroy();
      entry.answer.destroy();
    }
  };
  return new Promise((resolve) => {
    server.listen(0, "127.0.0.1", () => {
      control.port = server.address().port;
      control.close = () => {
        control.cut();
        server.close();
      };
      resolve(control);
    });
  });
}

// The id that a stream request asks after, read from its query.
const idOf = (search) => {
  const match = /^\?last_event_id=(\d+)$/.exec(search || "");
  return match ? Number(match[1]) : null;
};

// F-040: the page keeps the id of the last task event, and the next stream asks for what came
// after it (`last_event_id` in the address). The oracle stays up, so it keeps its history and
// replays the task that came while the stream was down. The proof that the page took the replayed
// event is the id in the address of the stream after the next cut: it is the newer one.
async function replay(env) {
  const { pair, engine } = env;
  const cutter = await startCutter(pair.backend);
  const view = { fresh: await startProxy(cutter, { serveProduct: true }), old: await startProxy(cutter) };
  view.fresh.state.shells.set("auto", makeShell(pair.rendered.html, pair.rendered.csp, pair.version));
  const context = await newContext(env);
  const rec = record(context, view);
  const askedAfter = (site, from) => rec.of(site, "/api/events", { from }).map((item) => item.search);
  try {
    const both = await openBoth(context, view);
    await waitFor(bothConnected(both.fresh, both.old), { timeoutMs: 8000 });
    await sleep(1000);
    const stamp = Date.now();
    await pair.createTask(`rp-${stamp}-a`);
    await sleep(1500);

    // The stream breaks and the next ones are refused. A task comes in while the pages are away.
    const cutAt = Date.now();
    cutter.refuse = true;
    cutter.cut();
    await sleep(600);
    await pair.createTask(`rp-${stamp}-b`);
    await sleep(2200);
    cutter.refuse = false;
    const back = await waitFor(bothConnected(both.fresh, both.old), { timeoutMs: 20000 });
    await sleep(1500);
    const first = { fresh: askedAfter("fresh", cutAt), old: askedAfter("old", cutAt) };
    const idA = { fresh: idOf(first.fresh[0]), old: idOf(first.old[0]) };
    const idLast = { fresh: idOf(first.fresh.at(-1)), old: idOf(first.old.at(-1)) };
    check(engine, "F-040", "after the cut both pages are connected again", back);
    check(engine, "F-040", "every stream request after the cut names the id of the last task event", idA.fresh !== null && idA.fresh === idA.old && idLast.fresh === idA.fresh && idLast.old === idA.old, JSON.stringify({ fresh: first.fresh, old: first.old }));

    // The next cut shows which id each page holds after the replay.
    const secondCut = Date.now();
    cutter.cut();
    const asked = await waitFor(() => askedAfter("fresh", secondCut).length >= 1 && askedAfter("old", secondCut).length >= 1, { timeoutMs: 15000 });
    const next = { fresh: askedAfter("fresh", secondCut), old: askedAfter("old", secondCut) };
    const idB = { fresh: idOf(next.fresh[0]), old: idOf(next.old[0]) };
    const newer = Boolean(asked) && idB.fresh !== null && idB.fresh === idB.old && idA.fresh !== null && idB.fresh > idA.fresh;
    check(engine, "F-040", "the page takes the id of the replayed event, as the old page does", newer, JSON.stringify({ before: idA, after: idB }));
  } finally {
    await context.close();
    cutter.close();
    view.fresh.close();
    view.old.close();
  }
}

// H-07 and F-040 against the real oracle. It keeps the last 128 events. A page that asks after an
// id older than the oldest event it has kept gets `gap_warning` first and then the oldest 63 events
// it has kept (the queue of a stream holds 64). The pages stay away while more events than that
// pass. A switch between two tasks makes two events, and a new task with its answer makes about
// two more. A route allows 60 calls a minute, so the events come from three routes.
async function evicted(env) {
  const { pair, engine } = env;
  const cutter = await startCutter(pair.backend);
  const view = { fresh: await startProxy(cutter, { serveProduct: true }), old: await startProxy(cutter) };
  view.fresh.state.shells.set("auto", makeShell(pair.rendered.html, pair.rendered.csp, pair.version));
  const context = await newContext(env);
  const rec = record(context, view);
  const askedAfter = (site, from) => rec.of(site, "/api/events", { from }).map((item) => item.search);
  const stats = async () => (await pair.api("GET", "/api/system/sse-stats")).json ?? {};
  // A call that the oracle answers with 429 waits for the next window and tries again.
  const retried = async (call) => {
    for (let attempt = 0; attempt < 12; attempt += 1) {
      const status = await call();
      if (status !== 429) return status;
      await sleep(1000);
    }
    return 429;
  };
  const post = (route, body) => retried(async () => (await fetch(`http://127.0.0.1:${pair.backend.port}${route}`, { method: "POST", body })).status);
  const create = (id) => retried(async () => (await pair.createTask(id)).status);
  const answer = (id) => {
    const form = new FormData();
    form.set("feedback_text", "done");
    form.set("selected_options", "[]");
    return post(`/api/tasks/${id}/submit`, form);
  };
  try {
    const both = await openBoth(context, view);
    await waitFor(bothConnected(both.fresh, both.old), { timeoutMs: 8000 });
    await sleep(1000);
    const stamp = Date.now();
    const [one, two] = [`ev-${stamp}-a`, `ev-${stamp}-b`];
    await create(one);
    await create(two);
    await sleep(1500);
    const before = await stats();
    const cutAt = Date.now();
    cutter.refuse = true;
    cutter.cut();
    await sleep(600);

    let rounds = 0;
    let latest = before.latest_event_id;
    while (latest - before.latest_event_id < 140 && rounds < 70) {
      await post(`/api/tasks/${rounds % 2 ? one : two}/activate`);
      if (rounds % 2 === 0) {
        const id = `ev-${stamp}-c${rounds}`;
        await create(id);
        await answer(id);
      }
      rounds += 1;
      if (rounds % 8 === 0) latest = (await stats()).latest_event_id;
      await sleep(100);
    }
    const sent = await stats();
    cutter.refuse = false;
    const back = await waitFor(bothConnected(both.fresh, both.old), { timeoutMs: 25000 });
    await sleep(2500);
    const reached = await stats();
    const asks = { fresh: askedAfter("fresh", cutAt), old: askedAfter("old", cutAt) };

    const events = sent.latest_event_id - before.latest_event_id;
    const warnings = reached.gap_warnings_emitted - before.gap_warnings_emitted;
    const lastIds = [asks.fresh.at(-1), asks.old.at(-1)].map(idOf);
    check(engine, "H-07", "a stream that asks after an evicted id gets the gap warning from the oracle", back && events > 128 && warnings === 2 && lastIds.every((id) => id === before.latest_event_id), JSON.stringify({ events, rounds, warnings, history: reached.history_size, asked: lastIds, before: before.latest_event_id }));

    const readsOf = (site) => {
      const open = rec.responses.find((item) => item.site === site && item.path === "/api/events" && item.status === 200 && item.t >= cutAt);
      return open ? rec.of(site, "/api/tasks", { from: open.t - 20, method: "GET" }).filter((item) => item.t <= open.t + 2000).length : null;
    };
    const reads = { fresh: readsOf("fresh"), old: readsOf("old") };
    // Both pages read the list when the stream opens and when the warning comes, and once more after the
    // replay, through one timer of 80 ms that each event starts again. How the 63 replayed events reach a
    // page differs from run to run. So a page counts one to three reads, and the two pages can differ by
    // two, in either direction. The check does not compare the pages. It asks that each page reads a few
    // times, and not once for each pause between the events.
    const few = (count) => count !== null && count >= 1 && count <= 4;
    check(engine, "H-07", "after the warning and the replay each page reads the list a few times, as the old page does", few(reads.fresh) && few(reads.old), JSON.stringify(reads));

    // The next cut shows the id that each page holds. It is the id of the last replayed event,
    // not the newest one, because the oracle replays from the oldest event that it kept.
    const secondCut = Date.now();
    cutter.cut();
    const asked = await waitFor(() => askedAfter("fresh", secondCut).length >= 1 && askedAfter("old", secondCut).length >= 1, { timeoutMs: 15000 });
    const held = { fresh: idOf(askedAfter("fresh", secondCut)[0]), old: idOf(askedAfter("old", secondCut)[0]) };
    const expected = reached.latest_event_id - reached.history_size + 1 + 62;
    check(engine, "F-040", "after a gap each page holds the id of the last event that the oracle replayed", Boolean(asked) && held.fresh === expected && held.old === expected, JSON.stringify({ held, expected }));
  } finally {
    await context.close();
    cutter.close();
    view.fresh.close();
    view.old.close();
  }
}

// H-10 as the row words it: the network refuses the stream. The page still opens a stream, which
// fails at once, so it polls the list while it tries again. Each failed attempt starts the poll
// over at once, so the reads do not come at an even pace. The two pages are compared on the
// attempts, on the reads and on the badge.
async function blocked(env) {
  const { pair, engine } = env;
  const context = await newContext(env);
  await context.route("**/api/events*", (route) => route.abort());
  const rec = record(context, pair);
  try {
    const mark = Date.now();
    const both = await openBoth(context, pair);
    await sleep(Math.max(0, 19000 - (Date.now() - mark)));
    const views = {};
    for (const [site, page] of [["fresh", both.fresh.page], ["old", both.old.page]]) {
      const attempts = rec.requests.filter((item) => item.site === site && item.path === "/api/events" && item.t >= mark).map((item) => item.t);
      // The pages start at different times, so the reads are counted from the first attempt.
      const reads = rec.of(site, "/api/tasks", { from: attempts[0] - 50, method: "GET" }).filter((item) => item.t <= attempts[0] + 14000);
      views[site] = { gaps: gaps(attempts), reads: reads.length, at: reads.map((item) => Math.round(item.t - attempts[0])), tries: attempts.map((time) => Math.round(time - attempts[0])), states: sequence((await watched(page)).pills) };
    }
    const { fresh, old } = views;
    const nominal = [1000, 2000, 4000];
    const early = (list) => list.length >= nominal.length && nominal.every((value, at) => near(list[at], value, TOLERANCE_MS + 250));
    const capped = (list) => list.slice(nominal.length).every((value) => near(value, 5000, TOLERANCE_MS + 250));
    check(engine, "H-10", "with the stream refused the attempts come after 1 s, 2 s, 4 s and then every 5 s", early(fresh.gaps) && early(old.gaps) && capped(fresh.gaps) && capped(old.gaps), JSON.stringify({ fresh: fresh.gaps.map(Math.round), old: old.gaps.map(Math.round) }));
    // The poll that is due 2 s after a read and the retry that is due 2 s after the error fall in
    // the same few milliseconds. Which of them comes first depends on the load. When the poll
    // comes first, the page makes two reads within a few milliseconds, and either page may do so.
    // Reads that are less than 100 ms apart count once.
    const bursts = (times) => times.filter((time, at) => at === 0 || time - times[at - 1] > 100).length;
    check(engine, "H-10", "with the stream refused the list is read at the same pace as the old page", bursts(fresh.at) >= 5 && Math.abs(bursts(fresh.at) - bursts(old.at)) <= 1, JSON.stringify({ rust: bursts(fresh.at), old: bursts(old.at), rustAt: fresh.at, rustTries: fresh.tries, oldAt: old.at, oldTries: old.tries }));
    check(engine, "H-10", "with the stream refused the badge goes to reconnecting and then to disconnected", JSON.stringify(fresh.states) === JSON.stringify(old.states) && fresh.states.includes("reconnecting") && fresh.states.at(-1) === "disconnected", JSON.stringify({ rust: fresh.states, old: old.states }));
  } finally {
    await context.close();
  }
}

// B-14 and B-16: what the page keeps about the tasks it has shown.
async function seen(env) {
  const { pair, engine } = env;
  const context = await newContext(env);
  try {
    const both = await openBoth(context, pair);
    await waitFor(bothConnected(both.fresh, both.old), { timeoutMs: 8000 });
    const store = (page) => page.evaluate(() => ({ seen: JSON.parse(sessionStorage.getItem("aiia:seen-task-ids") || "null"), mark: sessionStorage.getItem("aiia:offline-recovered-at") }));
    const ids = (value) => [...(value.seen || [])].sort();

    const stamp = Date.now();
    await pair.createTask(`seen-${stamp}-a`);
    await sleep(120);
    await pair.createTask(`seen-${stamp}-b`);
    await sleep(2200);
    const afterCreate = { fresh: await store(both.fresh.page), old: await store(both.old.page) };
    check(engine, "B-14", "the ids of new tasks are remembered as seen while the page is visible", JSON.stringify(ids(afterCreate.fresh)) === JSON.stringify(ids(afterCreate.old)) && ids(afterCreate.fresh).includes(`seen-${stamp}-b`), JSON.stringify({ fresh: ids(afterCreate.fresh).length, old: ids(afterCreate.old).length }));

    await both.fresh.page.reload({ waitUntil: "load" });
    await both.old.page.reload({ waitUntil: "load" });
    await sleep(2500);
    const afterReload = { fresh: await store(both.fresh.page), old: await store(both.old.page) };
    check(engine, "B-16", "a reload with tasks present keeps the seen ids and sets no recovery mark", JSON.stringify(ids(afterReload.fresh)) === JSON.stringify(ids(afterCreate.fresh)) && afterReload.fresh.mark === null && JSON.stringify(ids(afterReload.fresh)) === JSON.stringify(ids(afterReload.old)), JSON.stringify({ fresh: ids(afterReload.fresh).length, old: ids(afterReload.old).length }));

    // After an offline recovery only the tasks that the page has not seen are announced, and the
    // mark is spent by the first list that arrives.
    const known = ids(afterReload.fresh);
    await pair.createTask(`seen-${stamp}-c`);
    for (const page of [both.fresh.page, both.old.page]) {
      await page.evaluate((list) => {
        sessionStorage.setItem("aiia:seen-task-ids", JSON.stringify(list));
        sessionStorage.setItem("aiia:offline-recovered-at", String(Date.now()));
      }, known.slice(0, 1));
      await page.reload({ waitUntil: "load" });
    }
    await sleep(2500);
    const afterRecovery = { fresh: await store(both.fresh.page), old: await store(both.old.page) };
    check(engine, "B-16", "after the recovery the unseen tasks are recorded and the mark is spent", JSON.stringify(ids(afterRecovery.fresh)) === JSON.stringify(ids(afterRecovery.old)) && afterRecovery.fresh.mark === null && ids(afterRecovery.fresh).includes(`seen-${stamp}-c`) && ids(afterRecovery.fresh).length > 1, JSON.stringify({ fresh: ids(afterRecovery.fresh).length, old: ids(afterRecovery.old).length, marks: [afterRecovery.fresh.mark, afterRecovery.old.mark] }));
  } finally {
    await context.close();
  }
}

// H-10: no stream, so the page polls. The check runs without EventSource, as a page behind a
// proxy that blocks the stream would.
async function polling(env) {
  const { pair, engine } = env;
  const withoutStream = () => {
    Object.defineProperty(window, "EventSource", { value: undefined, configurable: true, writable: true });
  };

  const healthy = await newContext(env);
  await healthy.addInitScript(withoutStream);
  const healthyRec = record(healthy, pair);
  try {
    const both = await openBoth(healthy, pair);
    const mark = Date.now();
    await sleep(9000);
    const times = (site) => healthyRec.of(site, "/api/tasks", { from: mark, method: "GET" }).map((item) => item.t);
    const intervals = { fresh: gaps(times("fresh")), old: gaps(times("old")) };
    const steady = (list) => list.length >= 3 && list.every((value) => value > 1800 && value < 2600);
    check(engine, "H-10", "without a stream the list is read every 2 s", steady(intervals.fresh) && steady(intervals.old), JSON.stringify(intervals));

    for (const page of [both.fresh.page, both.old.page]) {
      await page.evaluate(() => {
        Object.defineProperty(document, "hidden", { configurable: true, get: () => true });
        Object.defineProperty(document, "visibilityState", { configurable: true, get: () => "hidden" });
        document.dispatchEvent(new Event("visibilitychange"));
      });
    }
    await sleep(500);
    const hiddenFrom = Date.now();
    await sleep(7000);
    const whileHidden = { fresh: healthyRec.of("fresh", "/api/tasks", { from: hiddenFrom }).length, old: healthyRec.of("old", "/api/tasks", { from: hiddenFrom }).length };
    check(engine, "H-10", "a hidden tab does not poll", whileHidden.fresh === 0 && whileHidden.old === 0, JSON.stringify(whileHidden));
  } finally {
    await healthy.close();
  }

  const failing = await newContext(env);
  await failing.addInitScript(withoutStream);
  await failing.route("**/api/tasks", (route) => (route.request().method() === "GET" ? route.fulfill({ status: 500, contentType: "application/json", body: '{"error":"down"}' }) : route.continue()));
  const failingRec = record(failing, pair);
  try {
    const mark = Date.now();
    await openBoth(failing, pair);
    await sleep(40000 - (Date.now() - mark));
    const intervals = {};
    for (const site of ["fresh", "old"]) intervals[site] = gaps(failingRec.of(site, "/api/tasks", { from: mark, method: "GET" }).map((item) => item.t));
    // The first reads come in a burst of two or three, in an order that depends on which answer
    // arrives first (the prompts or the failing list). Both pages do the same, so the burst is
    // left out. The first long gap is one step of 1.7 on the 2 s, and each next one is 1.7 times
    // the one before, plus the jitter.
    const steps = (list) => list.filter((value) => value > 1000);
    const grows = (list) => {
      const long = steps(list);
      if (long.length < 3 || long[0] < 3000 || long[0] > 4200) return false;
      return long.slice(1).every((value, at) => value / long[at] > 1.55 && value / long[at] < 1.95);
    };
    check(engine, "H-10", "after failed reads the interval grows by 1.7 with a jitter of up to 10 percent", grows(intervals.fresh) && grows(intervals.old), JSON.stringify({ fresh: intervals.fresh.map(Math.round), old: intervals.old.map(Math.round) }));
  } finally {
    await failing.close();
  }
}

// H-11: a 401 from the list. The first one reloads the page and the next one within 30 s shows
// the notice. Typed text stops the reload.
async function signIn(env) {
  const { pair, engine } = env;
  const context = await newContext(env);
  // The session ends while the pages are open. The list answers as the server does until both pages
  // have started and nothing is in flight, and 401 after that. A 401 at the start of a page would
  // reload it while the requests of its start are in flight, and the engine reports each of them as
  // aborted: Firefox as a warning, WebKit as a page error, which K-02 never allows. How many requests
  // are in flight depends on how fast the oracle answers, so such a run would pass or fail by luck.
  const session = { ended: false };
  await context.route("**/api/tasks", (route) => (route.request().method() === "GET" && session.ended ? route.fulfill({ status: 401, contentType: "application/json", body: '{"error":"sign in"}' }) : route.continue()));
  const pending = new Set();
  context.on("request", (request) => pending.add(request));
  context.on("requestfinished", (request) => pending.delete(request));
  context.on("requestfailed", (request) => pending.delete(request));
  // The event streams stay open. Any other request in flight means that a page is still starting.
  const quiet = () => [...pending].every((request) => new URL(request.url()).pathname === "/api/events");
  const outcome = {};
  const rec = record(context, pair);
  try {
    const both = await openBoth(context, pair);
    const settled = await waitFor(
      async () => {
        if (!(await bothConnected(both.fresh, both.old)()) || !quiet()) return false;
        await sleep(400);
        return quiet();
      },
      { timeoutMs: 20000, stepMs: 100 },
    );
    // The notice goes away by itself after 10 s, and a page reloads again 30 s after its first
    // reload. A notice counts only in the document that the reload made, which the navigation entry
    // tells, because the old page can show a notice for a moment before its reload ends.
    const shown = { fresh: null, old: null };
    const observe = async (site) => {
      const until = Date.now() + 40000;
      while (!shown[site] && Date.now() < until) {
        const seen = await outcome[site].page
          .evaluate(() => {
            const entry = performance.getEntriesByType("navigation")[0];
            return {
              reloaded: entry ? entry.type === "reload" : performance.navigation.type === 1,
              at: sessionStorage.getItem("aiia.signInReloadAt"),
              notice: document.body.innerText.includes("Your sign-in has ended"),
            };
          })
          .catch(() => null);
        if (seen && seen.reloaded && seen.notice) {
          const when = Date.now();
          // A document commits before any script of it runs, so the count is up to date here. The
          // wait is for the event of the commit, in case it is still on its way.
          await waitFor(() => outcome[site].counter.documents >= 2, { timeoutMs: 1000, stepMs: 25 });
          // Check 1 only wants the first reload (document 2). On a slow WebKit old page the 30 s
          // second reload can land before this snapshot; keep the live counter for check 2.
          shown[site] = { at: seen.at, documents: 2, when };
        } else await sleep(200);
      }
    };
    // The documents that a page loaded, and not its load events. A reload commits the new document
    // before any script of it runs. Its load event comes later, and a page that is slow to load shows
    // the notice before it. Each page has its first document now.
    for (const site of ["fresh", "old"]) {
      const { page } = both[site];
      const counter = { documents: 1 };
      page.on("framenavigated", (frame) => {
        if (frame === page.mainFrame()) counter.documents += 1;
      });
      outcome[site] = { page, counter };
    }
    const origin = Date.now();
    session.ended = true;
    // A new task makes both pages read the list, and the answer is 401.
    const created = await pair.createTask(`signin-${origin}`);
    await Promise.all(["fresh", "old"].map(observe));
    // A page that never showed the notice is described, so that a fail says what the page did.
    const state = { fresh: null, old: null };
    for (const site of ["fresh", "old"]) {
      const seen = shown[site];
      const reloadedAt = seen ? Number(seen.at) : Number.NaN;
      Object.assign(outcome[site], { documents: seen ? seen.documents : outcome[site].counter.documents, mark: Boolean(seen) && Number.isFinite(reloadedAt) && reloadedAt > 0 && seen.when - reloadedAt < 30000, notice: Boolean(seen) });
      if (!seen) {
        state[site] = await outcome[site].page.evaluate(() => ({
          nav: (performance.getEntriesByType("navigation")[0] || {}).type,
          hidden: document.hidden,
          mark: sessionStorage.getItem("aiia.signInReloadAt"),
          text: document.body.innerText.slice(0, 160),
          boxes: ["status-message", "no-content-status-message"].map((id) => {
            const el = document.getElementById(id);
            return el ? { id, display: getComputedStyle(el).display, text: el.textContent.slice(0, 40) } : null;
          }),
        }));
      }
    }
    const fresh = outcome.fresh;
    const old = outcome.old;
    const shownAt = { fresh: shown.fresh ? shown.fresh.when - origin : null, old: shown.old ? shown.old.when - origin : null };
    check(engine, "H-11", "a 401 reloads once, keeps the time in sessionStorage and then shows the notice", Boolean(settled) && created.status === 200 && fresh.documents === 2 && old.documents === 2 && fresh.mark && old.mark && fresh.notice && old.notice, JSON.stringify({ settled: Boolean(settled), created: created.status, fresh: [fresh.documents, fresh.mark, fresh.notice], old: [old.documents, old.mark, old.notice], shownAt, reads: { fresh: rec.of("fresh", "/api/tasks", { from: origin }).map((item) => item.t - origin), old: rec.of("old", "/api/tasks", { from: origin }).map((item) => item.t - origin) }, state }));

    // The next 401 after the 30 s gap reloads again. The first poll after a reload comes at about
    // 3 s and is inside the gap. The next one comes 30 s later, plus a jitter of up to 10 percent,
    // so the wait is long.
    const again = await waitFor(() => outcome.fresh.counter.documents >= 3 && outcome.old.counter.documents >= 3, { timeoutMs: 70000, stepMs: 250 });
    check(engine, "H-11", "after the 30 s gap the next 401 reloads the page again", again, JSON.stringify({ rust: outcome.fresh.counter.documents, old: outcome.old.counter.documents }));
  } finally {
    await context.close();
  }

  // Typed text is not lost to a reload.
  const typing = await newContext(env);
  try {
    const answers = { status: 200 };
    await typing.route("**/api/tasks", (route) => (route.request().method() === "GET" && answers.status === 401 ? route.fulfill({ status: 401, contentType: "application/json", body: '{"error":"sign in"}' }) : route.continue()));
    const both = await openBoth(typing, pair);
    await waitFor(bothConnected(both.fresh, both.old), { timeoutMs: 8000 });
    let loads = { fresh: 0, old: 0 };
    both.fresh.page.on("load", () => (loads.fresh += 1));
    both.old.page.on("load", () => (loads.old += 1));
    // The answer box is on the page that shows a task, and no task exists yet. The value is set
    // directly, as the old script reads it.
    for (const page of [both.fresh.page, both.old.page]) {
      await page.evaluate(() => {
        const box = document.getElementById("feedback-text");
        box.value = "keep this";
        box.dispatchEvent(new Event("input", { bubbles: true }));
      });
    }
    answers.status = 401;
    await pair.createTask(`signin-${Date.now()}`);
    await sleep(3500);
    const notices = { fresh: await both.fresh.page.evaluate(() => document.body.innerText.includes("Your sign-in has ended")), old: await both.old.page.evaluate(() => document.body.innerText.includes("Your sign-in has ended")) };
    const marks = { fresh: await both.fresh.page.evaluate(() => sessionStorage.getItem("aiia.signInReloadAt")), old: await both.old.page.evaluate(() => sessionStorage.getItem("aiia.signInReloadAt")) };
    check(engine, "H-11", "typed text stops the reload and the notice appears", loads.fresh === 0 && loads.old === 0 && notices.fresh && notices.old && marks.fresh === null && marks.old === null, JSON.stringify({ loads, notices, marks }));
  } finally {
    await typing.close();
  }
}

// H-06 and H-12: the server restarts under open pages.
async function restart(env) {
  const { pair, engine } = env;
  const context = await newContext(env);
  const rec = record(context, pair);
  try {
    const both = await openBoth(context, pair);
    const up = await waitFor(bothConnected(both.fresh, both.old), { timeoutMs: 8000 });
    check(engine, "H-06", "both pages show connected before the restart", up);
    await sleep(1500);
    const killed = Date.now();
    await pair.kill();
    await sleep(Math.max(0, 15500 - (Date.now() - killed)));
    const started = Date.now();
    await pair.start();
    const back = await waitFor(bothConnected(both.fresh, both.old), { timeoutMs: 40000 });
    const returned = Date.now();
    check(engine, "H-06", "both pages show connected again after the restart", back, `${returned - started} ms after the start`);
    await sleep(1500);

    const views = {};
    for (const [site, page] of [["fresh", both.fresh.page], ["old", both.old.page]]) {
      const history = (await watched(page)).pills.filter((entry) => entry.t >= killed - 300);
      const attempts = rec.of(site, "/api/events", { from: killed }).map((item) => item.t);
      const opened = rec.responses.find((item) => item.site === site && item.path === "/api/events" && item.status === 200 && item.t >= started);
      const read = opened ? rec.of(site, "/api/tasks", { from: opened.t - 20, method: "GET" })[0] : undefined;
      views[site] = { states: sequence(history), firstDelay: attempts.length ? attempts[0] - killed : null, gaps: gaps(attempts.filter((time) => time < started)), readAfterOpen: opened && read ? read.t - opened.t : null };
    }
    const { fresh, old } = views;
    check(engine, "H-06", "the badge goes to reconnecting and then to connected", fresh.states[0] === "reconnecting" && fresh.states.at(-1) === "connected" && JSON.stringify(fresh.states) === JSON.stringify(old.states), JSON.stringify({ rust: fresh.states, old: old.states }));
    const same = fresh.firstDelay !== null && near(fresh.firstDelay, old.firstDelay) && nearAll(fresh.gaps, old.gaps, TOLERANCE_MS + 250);
    check(engine, "H-06", "the delays between the attempts match the old page", same, JSON.stringify({ rust: [fresh.firstDelay, ...fresh.gaps], old: [old.firstDelay, ...old.gaps] }));
    check(engine, "H-12", "a full list read follows the first open after the restart", fresh.readAfterOpen !== null && fresh.readAfterOpen >= -20 && fresh.readAfterOpen < 900 && old.readAfterOpen !== null, JSON.stringify({ rust: fresh.readAfterOpen, old: old.readAfterOpen }));
  } finally {
    await context.close();
  }
}

// H-04: stop the server, reload, start it. The Rust page comes from the proxy, so it loads while
// the oracle is down. The old page does not: its shell comes from the oracle, and the offline
// page of the service worker (slice S8) is what brings it back. So the old page is not compared
// here. The checks are on the Rust page alone: it starts, it waits, it connects again by itself,
// and a reload after that shows the task, as the offline page would make it do.
async function offline(env) {
  const { pair, engine } = env;
  const context = await newContext(env);
  const rec = record(context, pair);
  try {
    const both = await openBoth(context, pair);
    await waitFor(bothConnected(both.fresh, both.old), { timeoutMs: 8000 });
    await pair.kill();
    await both.fresh.page.reload({ waitUntil: "load" });
    await sleep(4500);
    const startedLines = () => both.fresh.logs.console.filter((entry) => entry.text.startsWith("[aiia] started")).length;
    const whileDown = await pillOf(both.fresh.page);
    check(engine, "H-04", "the Rust page starts while the server is down and does not claim to be connected", startedLines() >= 2 && whileDown !== "connected" && both.fresh.logs.errors.length === 0, `starts ${startedLines()}, pill ${whileDown}, errors ${both.fresh.logs.errors.length}`);

    const restarted = Date.now();
    await pair.start();
    const back = await waitFor(async () => (await pillOf(both.fresh.page)) === "connected", { timeoutMs: 30000 });
    check(engine, "H-04", "the Rust page connects the stream by itself when the server is back", back, `${Date.now() - restarted} ms after the start`);
    // The page asks for the list when the stream opens, so the answer and the badge come within a few
    // tens of milliseconds of each other, and the poll above steps by 50 ms. Mostly the answer is in
    // when the poll looks. On a busy machine it can come after. So the check waits for the answer and
    // does not look once.
    const listed = await waitFor(async () => rec.responses.find((item) => item.site === "fresh" && item.path === "/api/tasks" && item.status === 200 && item.t >= restarted), { timeoutMs: 5000 });
    check(engine, "H-04", "a good list read follows the return of the server", Boolean(listed), listed ? `${listed.t - restarted} ms after the start` : "none");

    const taskId = `back-${Date.now()}`;
    await pair.createTask(taskId);
    await both.fresh.page.reload({ waitUntil: "load" });
    // The tabs are drawn by slice S3, so the check looks at the page that is shown.
    const shown = await waitFor(async () => {
      const content = await both.fresh.page.evaluate(() => document.getElementById("content-container")?.style.display);
      return content === "block" && (await pillOf(both.fresh.page)) === "connected";
    }, { timeoutMs: 15000 });
    check(engine, "H-04", "a reload after the return of the server shows the task and connects", shown);
  } finally {
    await context.close();
  }
}

const SECTIONS = { start, events, gap, tabs, heartbeat, replay, evicted, blocked, seen, polling, "sign-in": signIn, restart, offline };

async function main() {
  const playwright = loadPlaywright();
  let rendered;
  for (const engine of engines) {
    const pair = await startPair(rendered);
    rendered = pair.rendered;
    const browser = await playwright[engine].launch();
    try {
      for (const [name, body] of Object.entries(SECTIONS)) {
        if (only.length && !only.includes(name)) continue;
        console.log(`[${engine}] -- ${name}`);
        try {
          await body({ engine, browser, pair });
        } catch (error) {
          check(engine, name, "the section ran to the end", false, String(error && error.stack ? error.stack.split("\n").slice(0, 3).join(" | ") : error));
        }
        await sleep(1200);
      }
    } finally {
      await browser.close();
      pair.stop();
      await sleep(500);
    }
  }
  const failed = results.filter((item) => !item.pass);
  console.log(`\n${results.length - failed.length} of ${results.length} checks pass.`);
  if (failed.length) process.exitCode = 1;
}

main().catch((error) => {
  console.error(error);
  process.exit(1);
});
