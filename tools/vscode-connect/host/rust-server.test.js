// A suite for a real VS Code: the unchanged extension against the Rust Web UI.
//
// It runs inside the extension host of VS Code, as the tests in packages/vscode/test do, so it
// uses `require("vscode")` and the globals of Mocha's TDD interface. Do not start it by hand. Start
// `tools/vscode-connect/host/run.mjs`, which starts the Rust server, builds an extension folder
// from packages/vscode without touching it, writes the Mocha configuration and starts VS Code.
//
// The runner passes these variables:
//   AIIA_VSC_SERVER_URL   the base URL of the Rust server (a port of its own, a state dir of its own)
//   AIIA_VSC_SERVER_LOG   the file that the server writes its log to, shown when a wait times out
//
// The story has three steps, each a test:
//   1. The host reads serverUrl and holds a stream on the server.
//   2. The command that the status bar runs opens the panel. The page lives at
//      `vscode-webview://<id>`, so its stream and every request that follows are cross-origin.
//      The server counts one more subscriber when the page has connected.
//   3. A task made over HTTP is answered by the page itself. The task has the shortest countdown
//      that the server accepts (10 s). When it ends, the page posts the resubmit prompt to
//      `/api/tasks/<id>/submit`. No person and no click is needed, because a test in the extension
//      host cannot reach into the page. The answer on the server proves that the page showed the
//      task and that the write passed the guard with the origin of a real webview.
//
// Every wait has a deadline. A timeout names what it waited for and prints the end of the log of
// the server.

const assert = require("assert");
const fs = require("fs");
const vscode = require("vscode");

const EXTENSION_ID = "xiadengma.ai-intervention-agent";
const SERVER_URL = process.env.AIIA_VSC_SERVER_URL || "";
const SERVER_LOG = process.env.AIIA_VSC_SERVER_LOG || "";

function endOfServerLog() {
  try {
    const text = fs.readFileSync(SERVER_LOG, "utf8");
    return text.length > 3000 ? `...${text.slice(-3000)}` : text;
  } catch (error) {
    return `(no server log: ${error.message})`;
  }
}

function pause(ms) {
  return new Promise((resolve) => setTimeout(resolve, ms));
}

// Poll `probe` until it returns something truthy. The deadline is `ms`.
async function waitFor(what, probe, { ms = 30000, every = 500 } = {}) {
  const deadline = Date.now() + ms;
  let lastError = null;
  for (;;) {
    try {
      const value = await probe();
      if (value) return value;
    } catch (error) {
      lastError = error;
    }
    if (Date.now() > deadline) {
      const why = lastError ? ` (last error: ${lastError.message})` : "";
      throw new Error(`timed out after ${ms} ms waiting for ${what}${why}\n--- server log ---\n${endOfServerLog()}`);
    }
    await pause(every);
  }
}

async function call(method, route, json) {
  const init = { method, headers: { Accept: "application/json" }, signal: AbortSignal.timeout(15000) };
  if (json !== undefined) {
    init.body = JSON.stringify(json);
    init.headers["Content-Type"] = "application/json";
  }
  const response = await fetch(SERVER_URL + route, init);
  const text = await response.text();
  let body = null;
  try {
    body = JSON.parse(text);
  } catch {
    // not JSON
  }
  return { status: response.status, body, text };
}

// The number of event streams that the server holds. The stats route has a rate limit, so the
// probes below are half a second apart.
async function subscribers() {
  const answer = await call("GET", "/api/system/sse-stats");
  return answer.status === 200 ? answer.body.subscriber_count : -1;
}

suite("the extension with the Web UI server", function () {
  this.timeout(180000);

  let extension;

  suiteSetup(async () => {
    assert.ok(SERVER_URL, "AIIA_VSC_SERVER_URL is not set: start this suite with tools/vscode-connect/host/run.mjs");
    extension = vscode.extensions.getExtension(EXTENSION_ID);
    assert.ok(extension, `the extension ${EXTENSION_ID} is not loaded`);
    // The runner wrote serverUrl into the user settings before it started VS Code. Writing it
    // again makes the suite correct on its own, and it fires the change event if it was wrong.
    await vscode.workspace.getConfiguration("ai-intervention-agent").update("serverUrl", SERVER_URL, vscode.ConfigurationTarget.Global);
    await extension.activate();
    const health = await waitFor("the server to answer /api/health", async () => (await call("GET", "/api/health")).status === 200);
    assert.ok(health);
  });

  test("the host reads serverUrl and holds a stream on the server", async () => {
    assert.strictEqual(vscode.workspace.getConfiguration("ai-intervention-agent").get("serverUrl"), SERVER_URL);
    await waitFor("the stream of the host", async () => (await subscribers()) >= 1);
  });

  test("the panel opens and its page connects from the origin of a webview", async () => {
    const before = await subscribers();
    await vscode.commands.executeCommand("ai-intervention-agent.openPanel");
    await waitFor("the page to open its own stream", async () => (await subscribers()) > before, { ms: 90000 });
  });

  test("a task made over HTTP is answered by the page", async () => {
    const prompts = await call("GET", "/api/get-feedback-prompts");
    assert.strictEqual(prompts.status, 200, prompts.text);
    const resubmit = prompts.body.config.resubmit_prompt;
    assert.ok(typeof resubmit === "string" && resubmit.length > 0, "the server has no resubmit prompt, so the page has nothing to answer with");

    const id = `real-vscode-${Date.now()}`;
    const created = await call("POST", "/api/tasks", {
      task_id: id,
      prompt: "Made over HTTP. The page answers when the countdown ends.",
      predefined_options: ["alpha", "beta"],
      auto_resubmit_timeout: 10,
    });
    assert.strictEqual(created.status, 200, created.text);

    // What the task looked like at the last look, so that a timeout says whether the page ever
    // showed the countdown (`remaining_time` falls) or did nothing.
    let lastSeen = null;
    const done = await waitFor(
      "the page to answer the task",
      async () => {
        const answer = await call("GET", `/api/tasks/${id}`);
        const task = answer.body && answer.body.task;
        lastSeen = task ? { status: task.status, remaining_time: task.remaining_time } : { http: answer.status };
        return answer.status === 200 && task.status === "completed" ? task : null;
      },
      { ms: 120000, every: 1000 },
    ).catch((error) => {
      error.message += `\nthe task at the last look: ${JSON.stringify(lastSeen)}`;
      throw error;
    });
    assert.strictEqual(done.result.user_input, resubmit, "the answer is not the resubmit prompt of the server");
  });
});
