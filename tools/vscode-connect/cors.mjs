// Step 3, second half: what the server answers to the origin of a panel.
//
// A panel runs at `vscode-webview://<id>`, so each of its requests is cross-origin for the server.
// A browser may not open that scheme, so this script sends the same headers from Node.
//
// C01 to C60: one check for each of the 60 routes of `contract/routes.json`. For five origins
//   (the panel, the page of the server under two names, a stranger, `null`) it sends
//   - the preflight that a browser sends (`OPTIONS` with `Access-Control-Request-Method` and
//     `Access-Control-Request-Headers`), and
//   - the request itself with `Origin`.
//   The facts of a route are the status and the headers of every answer. The report puts the Rust
//   and the oracle facts side by side, so the preflight, the allow headers and the answers to the
//   real requests are compared header by header.
// C61: a client that accepts gzip. The facts are the raw `Content-Encoding` and `Vary`.
// C62: the set of origins that the server allows. Many spellings of an origin, with the preflight
//   and a write for each.
// C63: the write guard for every pair of `Origin` and `Sec-Fetch-Site` that a browser can send.
// C64: the answers that are not a success (404, 405, 400) still carry the CORS headers.
// C65: a request that the rate limiter refuses (429) still carries the CORS headers, so that the
//   page can read the refusal instead of seeing a network error.
//
// Requests ask for `Accept-Encoding: identity`, so that the body encoding is not part of the
// route facts. The two servers differ there on purpose (see C61).
//
// Two routes are not sent for an allowed origin because they act on the machine of the person who
// runs the checks: `POST /api/system/open-config-file` opens an editor and
// `POST /api/system/notifications/test` raises a desktop notification. They are sent for the
// origins that the write guard refuses, which proves that the guard stops them before the route.
// `POST /api/close` stops the server, so it goes last.
//
// What is normalized in a header before the two servers are compared, and why:
//   - the port of the server, in any value: the two servers cannot share a port;
//   - the order of the methods in `Allow`: it is a set;
//   - the value of `X-RateLimit-Remaining`: it follows the clock, the limit itself is kept;
//   - the nonce of the CSP and the time in the file name of an export: they change from one
//     request to the next.
//
// Usage: node tools/vscode-connect/cors.mjs [--out FILE] [--target rust|oracle] [--only C02]...

import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";

import { REPO, Results, Story, WEBVIEW_ORIGIN, api, oracleMissing, parseArgs, sleep, startServer } from "./lib.mjs";

const TEST = "tools/vscode-connect/cors.mjs";

const routes = JSON.parse(fs.readFileSync(path.join(REPO, "contract/routes.json"), "utf8")).routes;

// The routes that act on the host and must not be sent for an allowed origin.
const HOST_EFFECT = new Set(["POST /api/system/open-config-file", "POST /api/system/notifications/test"]);

// What a browser sends in a preflight for the requests of the page: JSON bodies and the language.
const PREFLIGHT_HEADERS = "content-type,accept-language";

const PAUSE = 120;

// A request that a route accepts. `{}` is enough for most: the answer is a refusal of the empty
// body, which carries the same CORS headers as an answer of success.
function concrete(route, method) {
  const key = `${method} ${route}`;
  const named = {
    "GET /api/tasks/<task_id>": { path: "/api/tasks/m-get" },
    "POST /api/tasks/<task_id>/activate": { path: "/api/tasks/m-activate/activate", json: {} },
    "POST /api/tasks/<task_id>/close": { path: "/api/tasks/m-close/close", json: {} },
    "POST /api/tasks/<task_id>/extend": { path: "/api/tasks/m-extend/extend", json: { seconds: 60 } },
    "POST /api/tasks/<task_id>/freeze": { path: "/api/tasks/m-freeze/freeze", json: {} },
    "GET /api/tasks/<task_id>/images/<int:index>": { path: "/api/tasks/m-get/images/0" },
    "POST /api/tasks/<task_id>/submit": { path: "/api/tasks/m-submit/submit", form: { feedback_text: "from the matrix" } },
    "POST /api/tasks": { path: "/api/tasks", json: { task_id: "m-created", prompt: "created by the matrix", auto_resubmit_timeout: 0 } },
    "POST /api/notify-new-tasks": { path: "/api/notify-new-tasks", json: { task_ids: [] } },
    "GET /fonts/<filename>": { path: "/fonts/missing.woff2" },
    "GET /icons/<filename>": { path: "/icons/icon-96.png" },
    "GET /sounds/<filename>": { path: "/sounds/deng.wav" },
    "GET /static/<path:filename>": { path: "/static/css/main.css" },
    "GET /static/css/<filename>": { path: "/static/css/main.css" },
    "GET /static/js/<filename>": { path: "/static/js/code-highlight.js" },
    "GET /static/locales/<filename>": { path: "/static/locales/en.json" },
    "GET /static/lottie/<filename>": { path: "/static/lottie/hourglass.json" },
  };
  if (named[key]) return named[key];
  return method === "POST" ? { path: route, json: {} } : { path: route };
}

// ---- one request, as facts -------------------------------------------------------------------

const VOLATILE = new Set(["date", "server", "connection", "keep-alive", "content-length", "x-ratelimit-reset", "transfer-encoding", "etag", "last-modified"]);

function headerSet(headers, server) {
  const out = {};
  for (const [name, value] of headers) {
    if (VOLATILE.has(name)) continue;
    let text = value.replaceAll(`:${server.port}`, ":<port>");
    if (name === "content-security-policy") text = text.replace(/'nonce-[^']*'/g, "'nonce-<n>'");
    if (name === "allow") text = text.split(/,\s*/).sort().join(", ");
    if (name === "x-ratelimit-remaining" && /^\d+$/.test(text)) text = "<n>";
    if (name === "content-disposition") text = text.replace(/\d{8}T\d{6}Z/g, "<time>");
    out[name] = text;
  }
  return Object.fromEntries(Object.entries(out).sort(([a], [b]) => (a < b ? -1 : 1)));
}

// One request. `origin` null sends none. `fetchSite` sets `Sec-Fetch-Site` as a browser would.
async function exchange(server, { method = "GET", path: target, origin = null, fetchSite = null, preflight = false, json, form, encoding = "identity", raw = false, body, contentType }) {
  const headers = { "Accept-Encoding": encoding };
  if (contentType) headers["Content-Type"] = contentType;
  if (origin !== null) headers.Origin = origin;
  if (fetchSite !== null) headers["Sec-Fetch-Site"] = fetchSite;
  let payload = body;
  if (preflight) {
    headers["Access-Control-Request-Method"] = method;
    headers["Access-Control-Request-Headers"] = PREFLIGHT_HEADERS;
  } else if (json !== undefined) {
    headers["Content-Type"] = "application/json";
    payload = JSON.stringify(json);
  } else if (form) {
    const data = new FormData();
    for (const [name, value] of Object.entries(form)) data.append(name, value);
    payload = data;
  }
  const response = await fetch(server.base + target, {
    method: preflight ? "OPTIONS" : method,
    headers,
    body: payload,
    redirect: "manual",
    signal: AbortSignal.timeout(30000),
  });
  let text = "";
  if (!preflight && target === "/api/events" && !raw) await response.body.cancel();
  else text = await response.text();
  let parsed = null;
  try {
    parsed = JSON.parse(text);
  } catch {
    // not JSON
  }
  return { response, text, json: parsed, status: response.status, headers: headerSet(response.headers, server) };
}

const facts = ({ status, headers }) => ({ status, headers });

// The short form that the later checks compare: the status, the allow header, and the refusal code.
const brief = ({ status, headers, json }) => ({
  status,
  allowOrigin: headers["access-control-allow-origin"] ?? null,
  vary: headers.vary ?? null,
  error: json && typeof json.error === "string" ? json.error : null,
});

async function setup(server) {
  for (const id of ["m-get", "m-activate", "m-close", "m-extend", "m-freeze", "m-submit"]) {
    const created = await api(server.base, "POST", "/api/tasks", {
      json: { task_id: id, prompt: `matrix ${id}`, auto_resubmit_timeout: 0, prompt_images: id === "m-get" ? [{ data: "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR4nGP4z8DwHwAFAAH/q842iQAAAABJRU5ErkJggg==" }] : [] },
    });
    assert.equal(created.status, 200, created.text);
  }
}

// ---- the routes ------------------------------------------------------------------------------

// The five origins. The first three are the allowed ones, the last two must be refused.
const originsOf = (server) => [
  ["panel", WEBVIEW_ORIGIN],
  ["self", `http://127.0.0.1:${server.port}`],
  ["localhost", `http://localhost:${server.port}`],
  ["foreign", "http://evil.example"],
  ["null", "null"],
];

// Origins that only get the preflight: a case variant of the panel scheme and a look-alike.
const EXTRA = [
  ["panel upper case", "VSCODE-WEBVIEW://ABC123"],
  ["not a panel", "https://vscode-webview.example"],
];

export const CHECK_ROWS = (() => {
  const rows = routes.flatMap((entry) => entry.methods.map((method) => ({ route: entry.path, method })));
  return rows.map((row, index) => ({ ...row, id: `C${String(index + 1).padStart(2, "0")}` }));
})();

const titleOf = (row) => `${row.method} ${row.route}: preflight and answer for the origins of a panel, the page itself and strangers`;

// Two routes change the server for everyone after them: one stops it and one rotates its token.
// Each gets a server of its own, so that no other check depends on where it stands in the list.
const OWN_SERVER = new Set(["POST /api/close", "POST /api/system/rotate-api-token"]);

// The order of the sends for one route. The default is a preflight and a request for each origin
// in turn. `POST /api/close` stops the server half a second after it answers, so everything else
// is sent first and the one request that may reach it is the one of the panel, the last one.
function planFor(key, origins) {
  const names = origins.map(([name]) => name);
  const plan = [];
  if (key === "POST /api/close") {
    for (const name of [...names, ...EXTRA.map(([extra]) => extra)]) plan.push([name, "preflight"]);
    for (const name of ["foreign", "null", "self", "localhost", "panel"]) plan.push([name, "request"]);
    return plan;
  }
  for (const name of names) plan.push([name, "preflight"], [name, "request"]);
  for (const [name] of EXTRA) plan.push([name, "preflight"]);
  return plan;
}

function notSentReason(key, name) {
  const allowed = name === "panel" || name === "self" || name === "localhost";
  if (allowed && HOST_EFFECT.has(key)) return "not sent: acts on the host";
  if (key === "POST /api/close" && (name === "self" || name === "localhost")) return "not sent: stops the server";
  return null;
}

async function routeChecks(target, rec, story, want) {
  const rows = CHECK_ROWS.filter((row) => want(row.id));
  if (rows.length === 0) return;
  const shared = await startServer(target, { story, name: `${target}-routes` });
  await setup(shared);
  for (const row of rows) {
    const key = `${row.method} ${row.route}`;
    const spec = concrete(row.route, row.method);
    await rec.check(row.id, titleOf(row), async () => {
      let server = shared;
      if (OWN_SERVER.has(key)) {
        server = await startServer(target, { story, name: `${target}-${row.id}` });
        await setup(server);
      }
      const origins = originsOf(server);
      const valueOf = new Map([...origins, ...EXTRA]);
      const collected = {};
      for (const [name, kind] of planFor(key, origins)) {
        collected[name] ??= {};
        const reason = kind === "request" ? notSentReason(key, name) : null;
        if (reason) {
          collected[name].request = reason;
          continue;
        }
        const answer = await exchange(server, { method: row.method, ...spec, origin: valueOf.get(name), preflight: kind === "preflight" });
        collected[name][kind] = facts(answer);
        await sleep(PAUSE);
      }
      // What must hold for every route on its own: a stranger never gets an allow header.
      for (const name of ["foreign", "null", "not a panel"]) {
        for (const answer of [collected[name].preflight, collected[name].request]) {
          if (answer && typeof answer === "object") {
            assert.equal(answer.headers["access-control-allow-origin"], undefined, `${name} got access-control-allow-origin on ${key}`);
          }
        }
      }
      return collected;
    });
  }
}

// ---- the checks that are not one route -------------------------------------------------------

// Spellings of an origin. The label says what the spelling tests, the function builds it from the
// port of the server.
const SPELLINGS = (port) => [
  ["panel", WEBVIEW_ORIGIN],
  ["panel, other id", "vscode-webview://abc"],
  ["panel, upper case", "VSCODE-WEBVIEW://ABC"],
  ["panel, mixed case", "VsCode-WebView://abc"],
  ["panel, no id", "vscode-webview://"],
  ["panel, three slashes", "vscode-webview:///"],
  ["panel, no slashes", "vscode-webview:abc"],
  ["panel, path", "vscode-webview://abc/index.html"],
  ["panel scheme as a suffix", "xvscode-webview://abc"],
  ["panel scheme as a prefix", "vscode-webview-x://abc"],
  ["vscode-file", "vscode-file://vscode-app"],
  ["own, 127.0.0.1", `http://127.0.0.1:${port}`],
  ["own, localhost", `http://localhost:${port}`],
  ["own, localhost upper case", `http://LOCALHOST:${port}`],
  ["own, ipv6 loopback", `http://[::1]:${port}`],
  ["own, https", `https://127.0.0.1:${port}`],
  ["own, trailing slash", `http://127.0.0.1:${port}/`],
  ["own, other port", `http://127.0.0.1:${port + 1}`],
  ["own, no port", "http://127.0.0.1"],
  ["foreign", "http://evil.example"],
  ["foreign, like the host", `http://127.0.0.1.evil.example:${port}`],
  ["null", "null"],
  ["file", "file://"],
];

const NOTIFY = { method: "POST", path: "/api/notify-new-tasks", json: { task_ids: [] } };

const TITLE_C62 = `the allowed-origin set: ${SPELLINGS(0).length} spellings of an origin, preflight and a write for each`;

async function extraChecks(target, rec, story, want) {
  if (!EXTRA_CHECKS.some(([id]) => want(id))) return;
  const server = await startServer(target, { story, name: `${target}-extras` });

  if (want("C61")) await rec.check("C61", "a client that accepts gzip: Content-Encoding and Vary of the answers", async () => {
    const out = {};
    for (const route of ["/api/get-notification-config", "/api/system/health"]) {
      const answer = await exchange(server, { path: route, origin: WEBVIEW_ORIGIN, encoding: "gzip, deflate, br" });
      assert.equal(answer.status, 200);
      assert.ok(answer.json, "the body must decode to JSON whatever the encoding is");
      out[route] = { contentEncoding: answer.headers["content-encoding"] ?? null, vary: answer.headers.vary ?? null };
      await sleep(PAUSE);
    }
    return out;
  });

  if (want("C62")) await rec.check("C62", TITLE_C62, async () => {
    const out = {};
    for (const [label, origin] of SPELLINGS(server.port)) {
      const preflight = await exchange(server, { method: "POST", path: "/api/notify-new-tasks", origin, preflight: true });
      await sleep(PAUSE);
      const write = await exchange(server, { ...NOTIFY, origin });
      await sleep(PAUSE);
      out[label] = { preflight: brief(preflight), write: brief(write) };
    }
    return out;
  });

  if (want("C63")) await rec.check("C63", "the write guard for each Origin with each Sec-Fetch-Site a browser can send", async () => {
    const out = {};
    for (const [originName, origin] of [["panel", WEBVIEW_ORIGIN], ["own", server.base], ["foreign", "http://evil.example"], ["none", null]]) {
      for (const fetchSite of [null, "same-origin", "same-site", "cross-site", "none"]) {
        const answer = await exchange(server, { method: "POST", path: "/api/system/ios-a2hs-dismiss", json: {}, origin, fetchSite });
        out[`origin ${originName}, site ${fetchSite ?? "absent"}`] = brief(answer);
        await sleep(PAUSE);
      }
    }
    return out;
  });

  if (want("C64")) await rec.check("C64", "answers that are not a success (404, 405, 400) still carry the CORS headers", async () => {
    const out = {};
    const cases = [
      ["unknown path", { path: "/api/does-not-exist" }],
      ["unknown task", { path: "/api/tasks/does-not-exist" }],
      ["wrong method", { method: "DELETE", path: "/api/tasks" }],
      ["bad json", { method: "POST", path: "/api/tasks", body: "{", contentType: "application/json" }],
    ];
    for (const [label, spec] of cases) {
      for (const [originName, origin] of [["panel", WEBVIEW_ORIGIN], ["foreign", "http://evil.example"]]) {
        const answer = await exchange(server, { ...spec, origin });
        out[`${label}, origin ${originName}`] = { ...facts(answer), error: answer.json && typeof answer.json.error === "string" ? answer.json.error : null };
        await sleep(PAUSE);
      }
    }
    return out;
  });

  if (want("C65")) await rec.check("C65", "a request that the rate limiter refuses (429) still carries the CORS headers", async () => {
    // Fourteen at once on a route with a limit of 10 a second. At least one must be refused.
    const burst = await Promise.all(Array.from({ length: 14 }, () => exchange(server, { path: "/api/get-notification-config", origin: WEBVIEW_ORIGIN })));
    const refused = burst.filter((answer) => answer.status === 429);
    assert.ok(refused.length > 0, `no 429 in ${burst.map((answer) => answer.status).join(",")}`);
    const [one] = refused;
    return { refused: true, status: one.status, headers: one.headers, error: one.json && typeof one.json.error === "string" ? one.json.error : null };
  });
}

const EXTRA_CHECKS = [
  ["C61", "a client that accepts gzip: Content-Encoding and Vary of the answers"],
  ["C62", TITLE_C62],
  ["C63", "the write guard for each Origin with each Sec-Fetch-Site a browser can send"],
  ["C64", "answers that are not a success (404, 405, 400) still carry the CORS headers"],
  ["C65", "a request that the rate limiter refuses (429) still carries the CORS headers"],
];

async function corsStory(target, rec, want) {
  const story = new Story(`cors-${target}`);
  try {
    await routeChecks(target, rec, story, want);
    await extraChecks(target, rec, story, want);
  } catch (error) {
    rec.record("C00", `story cors (${target}) could not run`, "fail", { detail: String(error.stack || error) });
  } finally {
    await story.close();
  }
}

export async function main(argv = process.argv.slice(2)) {
  const args = parseArgs(argv);
  // `--only C02 --only C62` runs those checks and no others.
  const want = (id) => args.only.length === 0 || args.only.includes(id);
  const recorders = [];
  const running = [];
  for (const target of args.targets) {
    const rec = new Results({ out: args.out, step: "cors", engine: "node", target, test: TEST });
    recorders.push(rec);
    const missing = target === "oracle" ? oracleMissing() : null;
    if (missing) {
      for (const row of CHECK_ROWS) if (want(row.id)) rec.skip(row.id, titleOf(row), missing);
      for (const [id, title] of EXTRA_CHECKS) if (want(id)) rec.skip(id, title, missing);
      continue;
    }
    running.push(corsStory(target, rec, want));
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
