// Step 2: the host side of the extension against each server, in Node, without VS Code.
//
// The real `sse-parser.ts`, `net-utils.ts` and `server-url.ts` come from a build of
// `packages/vscode` (`tsc -p .`). The real `extension.js` and `webview.js` run against a fake
// `vscode`, as the host tests of the extension do.
//
// Four stories run for each server, and the servers run side by side:
//   events:  the stream that `extension.ts` reads, with the real parser;
//   poll:    the answers that `extension.ts` and `webview.ts` read with `fetch`;
//   ext:     the whole host, from `activate` on;
//   restart: the same host while the server stops and starts again on its address.
//
// Usage: node tools/vscode-connect/host.mjs [--out FILE] [--target rust|oracle] [--only STORY]

import assert from "node:assert/strict";
import http from "node:http";
import path from "node:path";

import { Results, Story, api, canonical, oracleMissing, parseArgs, scrub, startServer } from "./lib.mjs";
import { compileExtension, loadPure, startExtension } from "./ext.mjs";

const TEST = "tools/vscode-connect/host.mjs";

// The numbers that follow the clock. Both servers send them and no two runs can agree.
const CLOCK_KEYS = ["server_time", "deadline", "remaining_time", "ts_unix", "created_at", "completed_at", "timestamp"];

// One entry for each check, so that a run that cannot start a story can still list them as skipped.
const TITLES = {
  H01: "the stream opens with 200 and text/event-stream",
  H02: "the first frame is the comment `: connected` and the real parser sees no event in it",
  H03: "task events arrive in order with new_status and stats, as extension.ts reads them",
  H04: "config_changed arrives after config.toml is edited",
  H05: "a reconnect with Last-Event-ID replays the events after it, in order, once",
  H06: "after a replay the stream goes on live with the next id",
  H07: "a quiet stream gets a heartbeat event",
  H08: "GET /api/tasks has the shape that extension.ts reads",
  H09: "after an answer the poll shows the next task active",
  H10: "GET /api/config answers what syncServerLanguage reads",
  H11: "GET /api/get-notification-config answers what the notification code reads",
  H12: "normalizeServerUrl accepts the URL of the server and keeps its origin",
  H13: "discardResponseBody lets the connection go",
  H20: "activate connects: sse.connected, a poll with ok=true, the status bar shows 0",
  H21: "the host takes the language of the server (zh-CN) for its own texts",
  H22: "a new task over HTTP: sse.task_changed, status bar 1, one notification with the prompt",
  H23: "a task answered over HTTP leaves the count at 0",
  H24: "a change of serverUrl moves the host to the new server",
  H25: "the host finds its way back to a server that stopped and started again",
};

// ---- an SSE client that reads like the extension ---------------------------------------------

// `http.get` with the headers of `extension.ts` (`Accept`, `Last-Event-ID`, and the `last_event_id`
// query), the chunks decoded as UTF-8, and the real `SseParser` in between.
function openStream({ story, base, SseParser, lastEventId = null, name = "stream" }) {
  const client = { events: [], raw: "", status: null, headers: null, closed: false, error: null };
  const parser = new SseParser((event) => client.events.push({ ...event, at: Date.now() }));
  let url = `${base}/api/events`;
  const headers = { Accept: "text/event-stream" };
  if (lastEventId !== null) {
    url += `?last_event_id=${encodeURIComponent(lastEventId)}`;
    headers["Last-Event-ID"] = String(lastEventId);
  }
  client.opened = new Promise((resolve) => {
    client.request = http.get(url, { headers }, (res) => {
      client.status = res.statusCode;
      client.headers = res.headers;
      res.setEncoding("utf8");
      res.on("data", (chunk) => {
        client.raw += chunk;
        parser.push(chunk);
      });
      res.on("end", () => {
        client.closed = true;
      });
      res.on("error", (error) => {
        client.error = error;
      });
      resolve(res);
    });
    client.request.on("error", (error) => {
      client.error = error;
      resolve(null);
    });
  });
  story.logSource(`${name} raw`, () => client.raw);
  story.onClose(() => client.request.destroy());
  client.close = () => client.request.destroy();
  return client;
}

// The events of a stream as plain facts: the type, the id and the JSON of the data.
function eventFacts(events) {
  return events.map((event) => {
    let data = event.data;
    try {
      data = JSON.parse(event.data);
    } catch {
      // not JSON: keep the text
    }
    return { id: event.id, type: event.type, data: scrub(data, CLOCK_KEYS) };
  });
}

const CREATE = (id, prompt, extra = {}) => ({
  task_id: id,
  prompt,
  predefined_options: ["yes", "no"],
  auto_resubmit_timeout: 0,
  ...extra,
});

// ---- story: events ---------------------------------------------------------------------------

async function eventsStory(target, rec, pure) {
  const story = new Story(`host-events-${target}`);
  try {
    const server = await startServer(target, { story });
    const { SseParser } = pure.sse;

    let first;
    await rec.check("H01", TITLES.H01, async () => {
      first = openStream({ story, base: server.base, SseParser, name: "stream 1" });
      await story.waitFor("the stream to answer", async () => first.status !== null || first.error);
      assert.equal(first.status, 200, `status ${first.status}`);
      const type = String(first.headers["content-type"] || "");
      assert.match(type, /^text\/event-stream/);
      return {
        status: first.status,
        contentType: type,
        cacheControl: first.headers["cache-control"] ?? null,
        accelBuffering: first.headers["x-accel-buffering"] ?? null,
      };
    });

    await rec.check("H02", TITLES.H02, async () => {
      await story.waitFor("the first frame", () => first.raw.length > 0);
      assert.ok(first.raw.startsWith(": connected\n\n"), `first bytes: ${JSON.stringify(first.raw.slice(0, 40))}`);
      assert.equal(first.events.length, 0, "the comment must not become an event");
      return { firstFrame: first.raw.slice(0, first.raw.indexOf("\n\n") + 2), events: first.events.length };
    });

    // The tasks of the story: one active, one pending, then the active one is answered.
    await rec.check("H03", TITLES.H03, async () => {
      const first1 = await api(server.base, "POST", "/api/tasks", { json: CREATE("vsc-a", "First question") });
      assert.equal(first1.status, 200, first1.text);
      const second = await api(server.base, "POST", "/api/tasks", { json: CREATE("vsc-b", "Second question") });
      assert.equal(second.status, 200, second.text);
      const answer = await api(server.base, "POST", "/api/tasks/vsc-a/submit", {
        form: (() => {
          const form = new FormData();
          form.append("feedback_text", "answered from the harness");
          form.append("selected_options", JSON.stringify(["yes"]));
          return form;
        })(),
      });
      assert.equal(answer.status, 200, answer.text);
      await story.waitFor("four task events", () => first.events.filter((event) => event.type === "task_changed").length >= 4);
      const seen = eventFacts(first.events);
      for (const event of seen) {
        assert.equal(typeof event.data.new_status, "string", `new_status in ${canonical(event)}`);
        assert.equal(typeof event.data.stats?.active, "number");
        assert.equal(typeof event.data.stats?.pending, "number");
      }
      return seen;
    });

    await rec.check("H04", TITLES.H04, async () => {
      const before = first.events.length;
      server.editConfig((text) => {
        assert.match(text, /^language = ".*"$/m, "no language key in the template");
        return text.replace(/^language = ".*"$/m, 'language = "en"');
      });
      const event = await story.waitFor(
        "config_changed after the edit",
        () => first.events.slice(before).find((candidate) => candidate.type === "config_changed"),
        { ms: 30000 },
      );
      assert.ok(Number(event.id) > 0, `id ${event.id}`);
      return eventFacts([event])[0];
    });

    await rec.check("H05", TITLES.H05, async () => {
      const ids = first.events.map((event) => Number(event.id)).filter((id) => Number.isFinite(id) && id > 0);
      assert.ok(ids.length >= 3, `ids ${ids}`);
      const cut = ids[0];
      const again = openStream({ story, base: server.base, SseParser, lastEventId: cut, name: "stream 2" });
      await story.waitFor("the replay", () => again.events.length >= ids.filter((id) => id > cut).length);
      assert.equal(again.status, 200);
      const replayed = again.events.map((event) => Number(event.id));
      assert.deepEqual(
        replayed,
        ids.filter((id) => id > cut),
        "the replay must be the events after the id, in order, without a repeat",
      );
      const original = eventFacts(first.events.filter((event) => Number(event.id) > cut));
      assert.deepEqual(eventFacts(again.events), original, "the replay must carry the same payloads");
      again.close();
      return { cut, replayedIds: replayed, firstFrame: again.raw.slice(0, again.raw.indexOf("\n\n") + 2) };
    });

    await rec.check("H06", TITLES.H06, async () => {
      const ids = first.events.map((event) => Number(event.id)).filter((id) => Number.isFinite(id) && id > 0);
      const lastSeenId = ids[ids.length - 1];
      assert.ok(lastSeenId > 0, `ids ${ids}`);
      const again = openStream({ story, base: server.base, SseParser, lastEventId: lastSeenId, name: "stream 3" });
      await story.waitFor("the stream to open", () => again.status !== null);
      assert.equal(again.status, 200);
      const created = await api(server.base, "POST", "/api/tasks", { json: CREATE("vsc-c", "Third question") });
      assert.equal(created.status, 200, created.text);
      const event = await story.waitFor("a live event on the reconnected stream", () => again.events[0]);
      assert.equal(Number(event.id), lastSeenId + 1, `id ${event.id} after ${lastSeenId}`);
      assert.equal(again.events.length, 1, "nothing is replayed after the last seen id");
      again.close();
      return eventFacts([event])[0];
    });

    await rec.check("H07", TITLES.H07, async () => {
      // The servers send it after 25 s without an event. The stream is quiet from here on.
      const quiet = openStream({ story, base: server.base, SseParser, name: "stream 4" });
      await story.waitFor("the stream to open", () => quiet.status !== null);
      const started = Date.now();
      const event = await story.waitFor("a heartbeat", () => quiet.events.find((candidate) => candidate.type === "heartbeat"), {
        ms: 45000,
        every: 100,
      });
      const waited = Date.now() - started;
      assert.ok(waited >= 15000 && waited <= 45000, `the heartbeat came after ${waited} ms`);
      const data = JSON.parse(event.data);
      assert.equal(typeof data.ts_unix, "number");
      quiet.close();
      return { type: event.type, id: event.id, keys: Object.keys(data).sort(), raw: scrub(data, CLOCK_KEYS) };
    });
  } catch (error) {
    rec.record("H00", `story events (${target}) could not run`, "fail", { detail: String(error.stack || error) });
  } finally {
    await story.close();
  }
}

// ---- story: poll -----------------------------------------------------------------------------

async function pollStory(target, rec, pure) {
  const story = new Story(`host-poll-${target}`);
  try {
    const server = await startServer(target, { story });
    // The headers of the status poll in `extension.ts`.
    const pollHeaders = { Accept: "application/json", "Cache-Control": "no-cache" };

    await rec.check("H08", TITLES.H08, async () => {
      for (const [id, prompt] of [
        ["vsc-1", "Question one"],
        ["vsc-2", "Question two \u4efb\u52a1 \u{1F600}"],
        ["vsc-3", "Question three"],
      ]) {
        const created = await api(server.base, "POST", "/api/tasks", { json: CREATE(id, prompt) });
        assert.equal(created.status, 200, created.text);
      }
      const poll = await api(server.base, "GET", "/api/tasks", { headers: pollHeaders });
      assert.equal(poll.status, 200);
      assert.match(poll.headers.get("content-type") || "", /^application\/json/);
      const body = poll.json;
      assert.equal(body.success, true);
      assert.equal(typeof body.stats.active, "number");
      assert.equal(typeof body.stats.pending, "number");
      assert.ok(Array.isArray(body.tasks));
      for (const task of body.tasks) {
        assert.equal(typeof task.task_id, "string");
        assert.equal(typeof task.status, "string");
        assert.equal(typeof task.prompt, "string");
      }
      assert.equal(body.stats.active, 1);
      assert.equal(body.stats.pending, 2);
      return scrub(body, CLOCK_KEYS);
    });

    await rec.check("H09", TITLES.H09, async () => {
      const form = new FormData();
      form.append("feedback_text", "ok");
      const answered = await api(server.base, "POST", "/api/tasks/vsc-1/submit", { form });
      assert.equal(answered.status, 200, answered.text);
      const poll = await api(server.base, "GET", "/api/tasks", { headers: pollHeaders });
      assert.equal(poll.json.stats.active, 1);
      assert.equal(poll.json.stats.pending, 1);
      return scrub(poll.json, CLOCK_KEYS);
    });

    await rec.check("H10", TITLES.H10, async () => {
      const response = await api(server.base, "GET", "/api/config", { headers: { Accept: "application/json" } });
      assert.equal(response.status, 200);
      assert.equal(typeof response.json.language, "string");
      return scrub(response.json, CLOCK_KEYS);
    });

    await rec.check("H11", TITLES.H11, async () => {
      const response = await api(server.base, "GET", "/api/get-notification-config", { headers: { Accept: "application/json" } });
      assert.equal(response.status, 200);
      assert.equal(response.json.status, "success");
      assert.equal(typeof response.json.config, "object");
      return scrub(response.json, CLOCK_KEYS);
    });

    await rec.check("H12", TITLES.H12, async () => {
      const { normalizeServerUrl } = pure.serverUrl;
      assert.equal(normalizeServerUrl(server.base), server.base);
      assert.equal(normalizeServerUrl(`${server.base}/`), server.base);
      assert.equal(normalizeServerUrl(server.base.replace("http://", "")), server.base);
      return { kept: true };
    });

    await rec.check("H13", TITLES.H13, async () => {
      const response = await fetch(`${server.base}/api/tasks`, { headers: pollHeaders });
      pure.net.discardResponseBody(response);
      const again = await api(server.base, "GET", "/api/health");
      assert.equal(again.status, 200);
      return { reusable: true };
    });
  } catch (error) {
    rec.record("H00", `story poll (${target}) could not run`, "fail", { detail: String(error.stack || error) });
  } finally {
    await story.close();
  }
}

// ---- story: ext ------------------------------------------------------------------------------

const statusText = (host) => host.statusBar().text;

async function extStory(target, rec, buildDir) {
  const story = new Story(`host-ext-${target}`);
  try {
    // A config that makes the server speak Chinese, so that the language sync has work to do.
    const server = await startServer(target, { story, config: (text) => text.replace(/^language = ".*"$/m, 'language = "zh-CN"') });
    const host = await startExtension({ buildDir, serverUrl: server.base, language: "en" });
    story.logSource("extension log", () => host.lines().join("\n"));
    story.onClose(() => host.stop());

    await rec.check("H20", TITLES.H20, async () => {
      await story.waitFor("sse.connected", () => host.events("sse.connected").length > 0);
      await story.waitFor("a poll with ok=true", () => host.events("server.poll").some((line) => line.includes("ok=true")));
      await story.waitFor("the status bar to show the count", () => /\$\(sparkle-filled\) 0$/.test(statusText(host)));
      assert.equal(host.statusBar().visible, true);
      return { statusBar: statusText(host), visible: host.statusBar().visible };
    });

    await rec.check("H21", TITLES.H21, async () => {
      await story.waitFor("the host language to change", () => host.events("i18n.hostLangChanged").length > 0);
      const line = host.events("i18n.hostLangChanged")[0];
      assert.match(line, /lang=zh-CN/);
      await story.waitFor("a Chinese tooltip", () => /\u5df2\u8fde\u63a5|\uff08/.test(String(host.statusBar().tooltip)));
      return { event: line.replace(/^\[[^\]]*\] /, "").replace(/^\[[^\]]*\] /, ""), tooltip: String(host.statusBar().tooltip) };
    });

    await rec.check("H22", TITLES.H22, async () => {
      const created = await api(server.base, "POST", "/api/tasks", { json: CREATE("vsc-1", "Please choose") });
      assert.equal(created.status, 200, created.text);
      await story.waitFor("sse.task_changed", () => host.events("sse.task_changed").some((line) => line.includes("taskId=vsc-1")));
      await story.waitFor("the status bar to show 1", () => /\$\(sparkle-filled\) 1$/.test(statusText(host)));
      await story.waitFor("the notification", () => host.state.notifications.length > 0);
      const note = host.state.notifications[0];
      assert.ok(note.message.includes("Please choose"), note.message);
      await story.waitFor("the notification config to be read", () => host.events("ext.dispatch_config").length > 0);
      return {
        statusBar: statusText(host),
        notification: note,
        dispatchConfig: host.events("ext.dispatch_config")[0].replace(/^(\[[^\]]*\] )+/, ""),
        nativeTools: host.state.nativeCalls.map((call) => path.basename(call.file)),
      };
    });

    await rec.check("H23", TITLES.H23, async () => {
      const form = new FormData();
      form.append("feedback_text", "done elsewhere");
      const answered = await api(server.base, "POST", "/api/tasks/vsc-1/submit", { form });
      assert.equal(answered.status, 200, answered.text);
      await story.waitFor("the status bar to show 0", () => /\$\(sparkle-filled\) 0$/.test(statusText(host)));
      return { statusBar: statusText(host) };
    });

    await rec.check("H24", TITLES.H24, async () => {
      const second = await startServer(target, { story, name: `${target}-second` });
      const before = host.lines().length;
      const subscribers = async (from) => (await api(from.base, "GET", "/api/system/sse-stats")).json.subscriber_count;
      assert.equal(await subscribers(server), 1, "the host holds one stream on the first server");
      host.changeServerUrl(second.base);
      // The logger drops a repeated `sse.connected` line, so the servers say who is connected.
      // The stats route has a rate limit, so the probes are a quarter of a second apart or more.
      await story.waitFor("the host to open its stream on the new server", async () => (await subscribers(second)) === 1, { ms: 30000, every: 250 });
      // The oracle notices a closed stream when it next writes to it, so it can take up to one
      // heartbeat (25 s) before the count drops. The deadline allows for that.
      await story.waitFor("the host to leave the first server", async () => (await subscribers(server)) === 0, { ms: 45000, every: 1000 });
      await story.waitFor("the config.update line", () => host.events("config.update", before).length > 0);
      const created = await api(second.base, "POST", "/api/tasks", { json: CREATE("vsc-z", "On the second server") });
      assert.equal(created.status, 200, created.text);
      await story.waitFor("the status bar to show 1", () => /\$\(sparkle-filled\) 1$/.test(statusText(host)));
      return { statusBar: statusText(host), moved: true };
    });
  } catch (error) {
    rec.record("H00", `story ext (${target}) could not run`, "fail", { detail: String(error.stack || error) });
  } finally {
    await story.close();
  }
}

// ---- story: restart --------------------------------------------------------------------------

// A person restarts the server while VS Code is open. The server comes back on the same address
// with the same state, and its event numbers start at 1 again, while the host still holds the last
// number of the old run and sends it on the next connection.
async function restartStory(target, rec, buildDir) {
  const story = new Story(`host-restart-${target}`);
  try {
    const name = `${target}-restart`;
    const first = await startServer(target, { story, name });
    const host = await startExtension({ buildDir, serverUrl: first.base, language: "en" });
    story.logSource("extension log", () => host.lines().join("\n"));
    story.onClose(() => host.stop());
    const subscribers = async (server) => (await api(server.base, "GET", "/api/system/sse-stats")).json.subscriber_count;

    await rec.check("H25", TITLES.H25, async () => {
      await story.waitFor("the host to open its stream", async () => (await subscribers(first)) === 1, { ms: 30000, every: 250 });
      // One event gives the host a last id to send when it connects again.
      const created = await api(first.base, "POST", "/api/tasks", { json: CREATE("r-1", "Before the restart") });
      assert.equal(created.status, 200, created.text);
      await story.waitFor("the status bar to show 1", () => /\$\(sparkle-filled\) 1$/.test(statusText(host)));
      const mark = host.lines().length;
      const ended = await first.stop();
      await story.waitFor("the host to notice that the server is gone", () => host.events("sse.disconnected", mark).length > 0, { ms: 30000 });
      const second = await startServer(target, { story, name, port: first.port, append: true });
      // The host tries again after 1 s, 2 s, 4 s and then every 5 s at most.
      await story.waitFor("the host to open a stream on the restarted server", async () => (await subscribers(second)) === 1, { ms: 45000, every: 1000 });
      const restored = (await api(second.base, "GET", "/api/tasks")).json;
      const next = await api(second.base, "POST", "/api/tasks", { json: CREATE("r-2", "After the restart") });
      assert.equal(next.status, 200, next.text);
      await story.waitFor("sse.task_changed for r-2", () => host.events("sse.task_changed", mark).some((line) => line.includes("taskId=r-2")));
      const shown = restored.stats.pending + restored.stats.active + 1;
      await story.waitFor("the status bar to count the new task", () => statusText(host).endsWith(` ${shown}`));
      return {
        firstServerEndedBy: ended,
        gapWarnings: host.events("sse.gap_warning", mark).length,
        tasksAfterRestart: restored.tasks.map((task) => [task.task_id, task.status]),
        statusBar: statusText(host),
      };
    });
  } catch (error) {
    rec.record("H00", `story restart (${target}) could not run`, "fail", { detail: String(error.stack || error) });
  } finally {
    await story.close();
  }
}

// ---- main ------------------------------------------------------------------------------------

export async function main(argv = process.argv.slice(2)) {
  const args = parseArgs(argv);
  const buildDir = compileExtension();
  const pure = loadPure(buildDir);
  const stories = {
    events: (target, rec) => eventsStory(target, rec, pure),
    poll: (target, rec) => pollStory(target, rec, pure),
    ext: (target, rec) => extStory(target, rec, buildDir),
    restart: (target, rec) => restartStory(target, rec, buildDir),
  };
  const selected = args.only.length > 0 ? args.only : Object.keys(stories);
  const recorders = [];
  const running = [];
  for (const target of args.targets) {
    const rec = new Results({ out: args.out, step: "host", engine: "node", target, test: TEST });
    recorders.push(rec);
    const missing = target === "oracle" ? oracleMissing() : null;
    if (missing) {
      for (const [id, title] of Object.entries(TITLES)) rec.skip(id, title, missing);
      continue;
    }
    for (const name of selected) {
      running.push(
        stories[name](target, rec).catch((error) =>
          rec.record("H00", `story ${name} (${target}) crashed`, "fail", { detail: String(error.stack || error) }),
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
