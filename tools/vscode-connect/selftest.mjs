// Tests of the harness itself: the parts that decide what a run reports. They start no browser and
// no product server. Run them with `node --test tools/vscode-connect/selftest.mjs`.
//
// Two of them guard a flake that the first three runs showed: P15 (the summary of the proxy
// record) read the record while a poll of the page was on its way to the server, and reported a
// request without a CORS header. The proxy now says when a request has no answer yet, and when the
// browser dropped it.
//
// Two more guard the flake that three runs on the 2.0.0 candidate showed in P16 (the summary of the
// messages that the page posted): one line of the page depends on whether a submit or the
// `task_changed` event that it causes arrives first, and the summary no longer counts it.

import assert from "node:assert/strict";
import http from "node:http";
import test from "node:test";

import { Story, WEBVIEW_ORIGIN } from "./lib.mjs";
import { isOrderDependentLog, summarizeExchanges, summarizeMessages } from "./page.mjs";
import { startWebviewProxy } from "./proxy.mjs";
import { build, compareRuns, exitCode, renderCompare, renderMarkdown } from "./report.mjs";

const PAGE = "http://page.invalid";

// A server that answers when the test says so. `release()` lets every waiting request go.
function gatedUpstream() {
  let open = null;
  const gate = new Promise((resolve) => {
    open = resolve;
  });
  const seen = [];
  const server = http.createServer(async (req, res) => {
    const record = { url: req.url, closed: false };
    seen.push(record);
    res.on("close", () => {
      record.closed = true;
    });
    await gate;
    if (!res.destroyed) {
      res.writeHead(200, { "content-type": "text/plain", "access-control-allow-origin": "vscode-webview://x" });
      res.end("ok");
    }
  });
  return new Promise((resolve) => {
    server.listen(0, "127.0.0.1", () => resolve({ server, port: server.address().port, release: open, seen }));
  });
}

async function withProxy(upstreamPort, run) {
  const story = new Story("selftest");
  try {
    const proxy = await startWebviewProxy({ story, upstream: `http://127.0.0.1:${upstreamPort}`, pageOrigin: PAGE });
    await run({ story, proxy });
  } finally {
    await story.close();
  }
}

// One request of the page through the proxy. Returns the client request and a promise of its answer.
function fromPage(proxy, route) {
  let request = null;
  const answer = new Promise((resolve, reject) => {
    request = http.get({ host: "127.0.0.1", port: proxy.port, path: route, headers: { origin: PAGE } }, (res) => {
      res.resume();
      res.on("end", () => resolve(res.statusCode));
    });
    request.on("error", reject);
  });
  return { request, answer };
}

test("a request that waits for the server has no status, and the answer gives it one", async () => {
  const upstream = await gatedUpstream();
  try {
    await withProxy(upstream.port, async ({ story, proxy }) => {
      const { answer } = fromPage(proxy, "/api/tasks");
      await story.waitFor("the upstream to hold the request", () => upstream.seen.length === 1);
      assert.equal(proxy.exchanges.length, 1);
      assert.equal(proxy.exchanges[0].swapped, true);
      assert.equal(proxy.exchanges[0].status, null, "no answer yet, so no status");
      upstream.release();
      assert.equal(await answer, 200);
      assert.equal(proxy.exchanges[0].status, 200);
      assert.equal(proxy.exchanges[0].response["access-control-allow-origin"], "vscode-webview://x");
    });
  } finally {
    upstream.release();
    upstream.server.closeAllConnections();
    upstream.server.close();
  }
});

test("a request that the browser drops before the answer is abandoned, and stays so", async () => {
  const upstream = await gatedUpstream();
  try {
    await withProxy(upstream.port, async ({ story, proxy }) => {
      const { request, answer } = fromPage(proxy, "/api/tasks");
      answer.catch(() => {});
      await story.waitFor("the upstream to hold the request", () => upstream.seen.length === 1);
      request.destroy();
      await story.waitFor("the proxy to see the browser go", () => proxy.exchanges[0].status !== null);
      assert.equal(proxy.exchanges[0].status, "abandoned");
      // The proxy cuts the upstream request next. That must not turn the record into an error.
      await story.waitFor("the proxy to cut the upstream request", () => upstream.seen[0].closed);
      assert.equal(proxy.exchanges[0].status, "abandoned");
    });
  } finally {
    upstream.release();
    upstream.server.closeAllConnections();
    upstream.server.close();
  }
});

test("a server that cannot be reached is an error and not an abandoned request", async () => {
  // Port 1 refuses a connection on a normal machine.
  await withProxy(1, async ({ story, proxy }) => {
    const { answer } = fromPage(proxy, "/api/tasks");
    assert.equal(await answer, 502);
    await story.waitFor("the record to hold the error", () => typeof proxy.exchanges[0].status === "string");
    assert.match(proxy.exchanges[0].status, /^error: /);
  });
});

// The record of a proxy, as P15 reads it. Only the fields that the summary uses.
function recordOf(exchanges) {
  const story = new Story("selftest-summary");
  // Ports like the real ones. A port of one digit would be found inside the panel origin.
  const ctx = { story, server: { state: "/state", port: 41001 }, panel: { proxy: { port: 41002, exchanges }, static: { port: 41003 } }, bark: { port: 41004 } };
  return { story, ctx };
}

const answered = (path, over = {}) => ({
  swapped: true,
  kind: "request",
  method: "GET",
  path,
  status: 200,
  response: { "access-control-allow-origin": WEBVIEW_ORIGIN, vary: "Accept-Encoding, Origin" },
  ...over,
});

test("the summary of the proxy record waits for a poll that is on its way", async () => {
  const exchanges = [answered("/api/config"), answered("/api/tasks", { status: null, response: null })];
  const { story, ctx } = recordOf(exchanges);
  try {
    // The poll is answered 300 ms after the summary starts, as a slow server would.
    setTimeout(() => Object.assign(exchanges[1], answered("/api/tasks")), 300);
    const rows = await summarizeExchanges(ctx);
    assert.equal(rows.length, 2);
    assert.ok(
      rows.every((text) => text.includes(`acao=${WEBVIEW_ORIGIN}`)),
      rows.join("\n"),
    );
  } finally {
    await story.close();
  }
});

test("the summary leaves out a request that the browser dropped, and names one that never gets an answer", async () => {
  const dropped = answered("/api/tasks?gone", { status: "abandoned", response: null });
  const { story, ctx } = recordOf([answered("/api/config"), dropped]);
  try {
    assert.equal((await summarizeExchanges(ctx)).length, 1);
    ctx.panel.proxy.exchanges.push(answered("/api/skills", { status: null, response: null }));
    await assert.rejects(summarizeExchanges(ctx, { ms: 200 }), /still waiting for the answer to GET \/api\/skills/);
  } finally {
    await story.close();
  }
});

test("a server that sent no CORS header still shows as a bad row", async () => {
  const bare = answered("/api/tasks", { response: { vary: "Accept-Encoding" } });
  const { story, ctx } = recordOf([bare]);
  try {
    const rows = await summarizeExchanges(ctx);
    assert.equal(rows.length, 1);
    assert.ok(!rows[0].includes(`acao=${WEBVIEW_ORIGIN}`), rows[0]);
    assert.match(rows[0], /acao=-/);
  } finally {
    await story.close();
  }
});

const row = (over = {}) => ({ id: "X01", title: "a check", step: "host", engine: "node", target: "rust", test: "t", status: "pass", detail: "", facts: { a: 1 }, ...over });
const run = (...rows) => rows;

// A context with only what the summary of the posted messages reads.
function messagesCtx(posted) {
  const log = (message) => ({ message: { type: "log", level: "debug", message } });
  return {
    server: { state: "/state/dir", port: 1111 },
    bark: { port: 2222 },
    panel: { proxy: { port: 3333 }, static: { port: 4444 }, posted: posted.map((line) => (typeof line === "string" ? log(line) : { message: line })), received: [] },
  };
}

const RACY_LINE = "Submitted ans-image but vsc-2 is on screen; form left untouched";

test("the summary of the posted messages does not see the line that only one order of two answers writes", () => {
  const quiet = summarizeMessages(messagesCtx(["Switching to task: ans-image", { type: "ready" }]));
  const racy = summarizeMessages(messagesCtx(["Switching to task: ans-image", RACY_LINE, { type: "ready" }]));
  assert.deepEqual(racy, quiet, "the line made the summary of one run differ from the other");
  assert.equal(quiet.posted.length, 2);
  // Whatever the page shows at that moment: a task id, nothing, or the word null.
  for (const shown of ["vsc-2", "null", "undefined", ""]) {
    assert.equal(isOrderDependentLog({ type: "log", message: `Submitted ans-text but ${shown} is on screen; form left untouched` }), true, shown);
  }
});

test("the summary of the posted messages still sees every other line, and a line of another type", () => {
  const base = summarizeMessages(messagesCtx(["Switching to task: ans-image"]));
  const other = summarizeMessages(messagesCtx(["Switching to task: ans-image", "Switching to task: ans-text"]));
  assert.notDeepEqual(other, base);
  const near = summarizeMessages(messagesCtx(["Switching to task: ans-image", "Submitted ans-image but vsc-2 is on screen"]));
  assert.notDeepEqual(near, base, "a line that only starts like the listed one must still count");
  const notALog = summarizeMessages(messagesCtx(["Switching to task: ans-image", { type: "showInfo", message: RACY_LINE }]));
  assert.notDeepEqual(notALog, base, "only a log line is left out");
  assert.equal(isOrderDependentLog(null), false);
});

test("three equal runs have no flake", () => {
  const same = () => run(row(), row({ target: "oracle" }), row({ id: "X02", facts: { b: [1, 2] } }));
  const result = compareRuns([same(), same(), same()]);
  assert.equal(result.flaky.length, 0);
  assert.equal(result.stable, result.rows);
  assert.match(renderCompare(result), /runs 3: 3 rows, stable 3, flaky 0/);
});

test("a status that changes in one run is a flake and the text names the run", () => {
  const fine = () => run(row(), row({ target: "oracle" }));
  const broken = run(row({ status: "fail", detail: "AssertionError: boom\nat somewhere", facts: null }), row({ target: "oracle" }));
  const result = compareRuns([fine(), broken, fine()]);
  assert.equal(result.flaky.length, 1);
  assert.equal(result.flaky[0].target, "rust");
  const text = renderCompare(result);
  assert.match(text, /FLAKE X01/);
  assert.match(text, /run 2: fail AssertionError: boom/);
  assert.match(text, /run 1: pass/);
});

test("facts that change between runs are a flake, with the place of the change", () => {
  const first = run(row({ facts: { list: ["a", "b"], n: 1 } }));
  const second = run(row({ facts: { list: ["a", "c"], n: 1 } }));
  const result = compareRuns([first, second]);
  assert.equal(result.flaky.length, 1);
  assert.match(renderCompare(result), /\$\.list\[1\]: first run "b"  \|  last run "c"/);
});

test("a row that one run does not have is a flake", () => {
  const result = compareRuns([run(row(), row({ id: "X02" })), run(row())]);
  assert.equal(result.flaky.length, 1);
  assert.equal(result.flaky[0].id, "X02");
  assert.match(renderCompare(result), /run 2: no row/);
});

test("a difference is known only with a reason, and a known one does not fail the run", () => {
  const rows = run(row({ facts: { v: "a" } }), row({ target: "oracle", facts: { v: "b" } }));
  const bare = build(rows, []);
  assert.equal(bare.totals.diff, 1);
  assert.equal(exitCode(bare), 1);
  const excused = build(rows, [{ id: "X01", why: "the servers differ on purpose" }]);
  assert.equal(excused.totals.known, 1);
  assert.equal(excused.totals.diff, 0);
  assert.equal(exitCode(excused), 0);
  assert.equal(excused.lines[0].verdict, "known");
  assert.match(excused.lines[0].detail[0], /^known: the servers differ on purpose/);
  const elsewhere = build(rows, [{ id: "X01", engine: "webkit", why: "another engine" }]);
  assert.equal(elsewhere.totals.diff, 1, "a reason for one engine does not cover another");
});

test("the Markdown table escapes what would break a cell or start a tag", () => {
  const rows = run(row({ title: "GET /fonts/<filename> | a & b" }), row({ title: "GET /fonts/<filename> | a & b", target: "oracle" }));
  const text = renderMarkdown(build(rows, []));
  const lines = text.split("\n");
  assert.equal(lines.length, 3);
  assert.equal(lines[2], "| X01 | node | pass | pass | same | GET /fonts/&lt;filename&gt; \\| a &amp; b |");
});

test("a skip is counted apart from a pass and never makes a pair the same", () => {
  const rows = run(row(), row({ target: "oracle", status: "skip", detail: "no oracle", facts: null }));
  const result = build(rows, []);
  assert.equal(result.totals.pass.rust, 1);
  assert.equal(result.totals.skip.oracle, 1);
  assert.equal(result.totals.same, 0);
  assert.equal(result.lines[0].verdict, "-");
});
