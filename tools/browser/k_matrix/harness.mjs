// What the cells of the matrix share: the pair of servers, the browser contexts, the log of a page
// and the steady screenshot.
//
// One pair is the Python oracle and the Rust server, both in the same language, both given the same
// API calls in the same order. A call goes through `Pair.seed`, which runs one function against the
// old server and then against the new one, records every call, and fails when the two lists differ.
// A step that only one server supports must not go through here. The matrix has none.

import fs from "node:fs";
import path from "node:path";
import { REPO, captureConsole, holdColorScheme, sleep, startOracle, startRust } from "../../ui-dev/lib.mjs";

// Firefox runs on request (`--engine firefox`). It is not in the default set: the matrix of the
// two engines that the CI runs stays what it was.
export const ENGINES = ["chromium", "webkit", "firefox"];
export const DEFAULT_ENGINES = ["chromium", "webkit"];
export const THEMES = ["light", "dark"];
export const LANGS = ["en", "zh-CN", "zh-TW"];
export const VIEWPORTS = {
  desktop: { viewport: { width: 1280, height: 900 }, deviceScaleFactor: 1 },
  phone: { viewport: { width: 390, height: 844 }, deviceScaleFactor: 2, isMobile: true, hasTouch: true },
};

// The time the pages see in the states that need a still clock: 2026-06-15 12:00:00 UTC.
export const FIXED_TIME = Date.UTC(2026, 5, 15, 12, 0, 0);

// Two small scripts for the contexts that need them. They are plain page scripts, with no fake
// timers: the clock of Playwright hands out timer ids of 1e12 and more, which do not fit the
// 32-bit handle that `web-sys` keeps for `clearTimeout`, so the Rust page could cancel nothing
// under it and logged "closure invoked after being dropped" for every timer it had dropped.
//
// `Date` stands still. The countdown of a task reads it.
export async function freezeDate(context) {
  await context.addInitScript((fixed) => {
    const RealDate = Date;
    class FixedDate extends RealDate {
      constructor(...args) {
        if (args.length === 0) super(fixed);
        else super(...args);
      }

      static now() {
        return fixed;
      }
    }
    window.Date = FixedDate;
  }, FIXED_TIME);
}

// A toast lives 1800 ms. A picture needs it to stay, so a timer of exactly 1800 ms runs for ten
// minutes instead. Both pages ask for 1800 only to hide the toast.
export async function stretchToastTimer(context) {
  await context.addInitScript(() => {
    const real = window.setTimeout.bind(window);
    window.setTimeout = (callback, delay, ...rest) => real(callback, delay === 1800 ? 600000 : delay, ...rest);
  });
}

// ---- the servers -----------------------------------------------------------------------------

function makeApi(server) {
  return async function api(method, route, body) {
    for (let attempt = 0; attempt < 6; attempt += 1) {
      const response = await fetch(server.base + route, {
        method,
        headers: body === undefined ? {} : { "content-type": "application/json" },
        body: body === undefined ? undefined : JSON.stringify(body),
      });
      const text = await response.text();
      if (response.status === 429) {
        // The limiter of the oracle answers a burst with 429. The call did not happen: ask again.
        await sleep(1500);
        continue;
      }
      server.calls.push({ method, route, body: body ?? null, status: response.status });
      let json = null;
      try {
        json = JSON.parse(text);
      } catch {
        // not JSON
      }
      return { status: response.status, json, text };
    }
    throw new Error(`${method} ${route} stayed at 429`);
  };
}

// The oracle and the Rust server for one language. The oracle reads its language from the config
// file at the start, so the file is written first, with the text of the default config and only the
// language changed: that is what `render()` of `lib.mjs` writes too, minus its wait.
export async function startPair({ work, lang }) {
  const stateDir = path.join(work, "oracle-state");
  fs.mkdirSync(stateDir, { recursive: true });
  const template = fs.readFileSync(path.join(REPO, "config.toml.default"), "utf8");
  fs.writeFileSync(path.join(stateDir, "config.toml"), template.replace(/^language = ".*"$/m, `language = "${lang}"`));
  const oracle = await startOracle({ work, prompt: "", options: "" });
  let rust;
  try {
    rust = await startRust({ work, prompt: "", options: "", language: lang });
  } catch (error) {
    oracle.stop();
    throw error;
  }
  const old = { kind: "old", base: oracle.base, calls: [], stop: oracle.stop };
  const next = { kind: "new", base: rust.base, calls: [], stop: rust.stop, log: rust.log };
  return {
    old,
    new: next,
    lang,
    // Run `fn(api)` against the old server, then against the new one.
    async seed(fn) {
      await fn(makeApi(old));
      await fn(makeApi(next));
    },
    // The two servers got the same calls with the same answers.
    sameCalls() {
      const left = JSON.stringify(old.calls);
      const right = JSON.stringify(next.calls);
      return left === right ? null : `old ${left.slice(0, 300)} / new ${right.slice(0, 300)}`;
    },
    stop() {
      old.stop();
      next.stop();
    },
  };
}

// ---- the browser -----------------------------------------------------------------------------

export function contextOptions({ viewport, theme, engine }) {
  const base = { ...VIEWPORTS[viewport] };
  // Playwright refuses `isMobile` in Firefox. The phone there is the same size and pixel ratio with touch.
  if (engine === "firefox") delete base.isMobile;
  return {
    ...base,
    locale: "en-US",
    timezoneId: "UTC",
    colorScheme: theme,
    // Both pages honour it: the rule is in `main.css`, which both of them load.
    reducedMotion: "reduce",
    serviceWorkers: "block",
  };
}

export async function newContext(browser, { viewport, theme }) {
  const context = await browser.newContext(contextOptions({ viewport, theme, engine: browser.browserType().name() }));
  // `openSide` needs the theme to hold it in Firefox (see `holdColorScheme`).
  context.aiiaTheme = theme;
  await context.addInitScript((value) => {
    try {
      localStorage.setItem("theme-preference", value);
    } catch {
      // storage is off
    }
  }, theme);
  return context;
}

// Network requests in flight, without the event stream, which stays open for good.
function trackNetwork(page) {
  const open = new Set();
  const skip = (request) => /\/api\/events(\?|$)/.test(request.url());
  page.on("request", (request) => {
    if (!skip(request)) open.add(request);
  });
  const done = (request) => open.delete(request);
  page.on("requestfinished", done);
  page.on("requestfailed", done);
  return {
    // Wait until nothing was in flight for `quiet` ms, at most `cap` ms.
    async idle(quiet = 400, cap = 8000) {
      const start = Date.now();
      let since = Date.now();
      while (Date.now() - start < cap) {
        if (open.size > 0) since = Date.now();
        else if (Date.now() - since >= quiet) return true;
        await sleep(50);
      }
      return false;
    },
  };
}

// A side is one page of one server, with its logs and its network tracker.
export async function openSide({ context, server, kind, path: route = "/", waitStarted = kind === "new" }) {
  const page = await context.newPage();
  const logs = { console: [], errors: [], failed: [], http: [] };
  captureConsole(page, logs);
  page.on("pageerror", (error) => logs.errors.push(String(error && error.message ? error.message : error)));
  page.on("requestfailed", (request) => logs.failed.push(`${request.method()} ${new URL(request.url()).pathname} ${request.failure()?.errorText ?? ""}`.trim()));
  page.on("response", (response) => {
    if (response.status() >= 400) logs.http.push(`${response.status()} ${response.request().method()} ${new URL(response.url()).pathname}`);
  });
  const net = trackNetwork(page);
  await page.goto(`${server.base}${route}`, { waitUntil: "load", timeout: 30000 });
  // Firefox gives the first document of a context with a Cross-Origin-Opener-Policy the system
  // scheme. The page loads again with the scheme of the context, and what the first load logged goes.
  if (await holdColorScheme(page, context.aiiaTheme)) {
    logs.console.length = 0;
    logs.errors.length = 0;
    logs.failed.length = 0;
    logs.http.length = 0;
  }
  if (waitStarted) {
    const start = Date.now();
    while (!logs.console.some((entry) => entry.text.includes("[aiia] started"))) {
      if (Date.now() - start > 20000) throw new Error("the Rust page did not log [aiia] started");
      await sleep(50);
    }
  }
  await net.idle();
  return { kind, server, context, page, logs, net, views: [], notes: [] };
}

// Let the fonts finish and the page paint, so that the next picture is the final one.
export async function settle(side) {
  await side.net.idle();
  await side.page.evaluate(async () => {
    await document.fonts.ready;
    await new Promise((resolve) => requestAnimationFrame(() => requestAnimationFrame(resolve)));
  });
  await sleep(150);
}

// The viewport, or the whole page, as PNG bytes. Two pictures in a row must be the same bytes;
// when they never are, the last one is returned and `unstable` says so.
export async function steadyShot(page, { full = false, clip } = {}) {
  let last = null;
  for (let attempt = 0; attempt < 8; attempt += 1) {
    const png = await page.screenshot({ type: "png", fullPage: full, clip, animations: "disabled", caret: "hide", scale: "device" });
    if (last && png.equals(last)) return { png, unstable: false };
    last = png;
    await sleep(150);
  }
  return { png: last, unstable: true };
}

// Console messages of a side as the lines that K-02 looks at: errors, warnings, page errors, failed
// requests and HTTP answers of 400 and up. Hosts and ports are removed so that two servers compare.
export function logLines(logs, { network = true } = {}) {
  const clean = (text) => text.replace(/127\.0\.0\.1:\d+/g, "HOST").replace(/\s+/g, " ").trim();
  // Playwright says so for each page when `serviceWorkers` is "block", which the contexts use so
  // that no cache of a worker sits between a page and its server. It is not the page's message.
  const harness = /Service Worker registration blocked by Playwright/;
  // A state that stops the server ("closed") ends with refused connections in both pages. With
  // `network: false` those lines are left out and only the page's own errors count.
  const refused = /Failed to load resource|ERR_CONNECTION_REFUSED|ERR_INCOMPLETE_CHUNKED_ENCODING|Failed to fetch|NS_ERROR_CONNECTION_REFUSED|NS_ERROR_NET_RESET|NetworkError when attempting to fetch resource/;
  const lines = [];
  for (const entry of logs.console) {
    if ((entry.type === "error" || entry.type === "warning") && !harness.test(entry.text) && (network || !refused.test(entry.text))) {
      lines.push(`console.${entry.type}: ${clean(entry.text)}`);
    }
  }
  for (const error of logs.errors) lines.push(`pageerror: ${clean(error)}`);
  if (network) {
    // A request that the page cancels itself is not a fault. Both pages cancel a read when a newer
    // one starts, and a loaded machine makes them overlap. WebKit says "cancelled", Chromium
    // says "net::ERR_ABORTED" and Firefox says "NS_ERROR_ABORT".
    const cancelled = /(?:cancelled|net::ERR_ABORTED|NS_ERROR_ABORT)$/;
    for (const failure of logs.failed) if (!cancelled.test(failure)) lines.push(`requestfailed: ${clean(failure)}`);
    for (const answer of logs.http) lines.push(`http: ${clean(answer)}`);
  }
  // A set: a page that keeps retrying a dead server logs the same line again and again.
  return [...new Set(lines)].sort();
}
