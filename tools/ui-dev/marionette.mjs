// Marionette, for the few facts of Firefox that a Playwright script cannot reach. A script of a test has
// no chrome privileges in Playwright's Firefox, so it cannot send the browser a notification that the
// operating system sends, nor read a preference back. Marionette can run a script with chrome privileges
// (`Services`, `ChromeUtils`). The binary of Playwright is a Nightly build with Marionette in it.
//
// Two ways to get a session:
//
//   1. A Firefox of its own, with a new profile (no Playwright):
//        const firefox = await startFirefox({ prefs: { "network.http.network-changed.timeout": 600 } });
//        await firefox.navigate("http://127.0.0.1:8080/");
//        await firefox.stop();
//   2. The Firefox that Playwright launched. Start it with `args: ["-marionette",
//      "-remote-allow-system-access"]`, open a page in it (Marionette waits for a window), then
//        const marionette = await connectMarionette({ port: 2828 });
//      The port is `marionette.port`, 2828 unless a profile says other. Playwright's profile cannot say.
//
// Both give { command, content, chrome, getPref, sendNetworkChange, consoleLines }:
//   await firefox.content("return document.title");        // a script in the page
//   await firefox.chrome("return Services.io.offline");    // a script with chrome privileges
//   await firefox.getPref("network.http.network-changed.timeout");
//   await firefox.sendNetworkChange();                     // what the network link service sends
//   await firefox.consoleLines(/interrupted/);             // lines of the browser console
//
// `AIIA_FIREFOX_BINARY` names the executable of `startFirefox`. Otherwise the first `firefox-*` folder of
// `PLAYWRIGHT_BROWSERS_PATH` (default `/private/tmp/aiia-pw-browsers`) gives it.
import { spawn } from "node:child_process";
import fs from "node:fs";
import net from "node:net";
import os from "node:os";
import path from "node:path";
import { freePort, sleep } from "./lib.mjs";

function firefoxBinary() {
  if (process.env.AIIA_FIREFOX_BINARY) return process.env.AIIA_FIREFOX_BINARY;
  const root = process.env.PLAYWRIGHT_BROWSERS_PATH || "/private/tmp/aiia-pw-browsers";
  const folder = fs.existsSync(root) ? fs.readdirSync(root).find((name) => /^firefox-\d+$/.test(name)) : null;
  if (!folder) throw new Error(`no firefox-* folder in ${root}: run \`npx playwright install firefox\` or set AIIA_FIREFOX_BINARY`);
  const candidates = [
    path.join(root, folder, "firefox/Nightly.app/Contents/MacOS/firefox"),
    path.join(root, folder, "firefox/firefox"),
    path.join(root, folder, "firefox/firefox.exe"),
  ];
  const found = candidates.find((candidate) => fs.existsSync(candidate));
  if (!found) throw new Error(`no Firefox executable in ${path.join(root, folder)}`);
  return found;
}

// Connects to the Marionette port, trying again until Firefox listens, and opens a session.
//   port: the Marionette port. hasExited: a function that tells that Firefox is gone.
// Returns { command, content, chrome, getPref, sendNetworkChange, consoleLines, navigate, close }.
export async function connectMarionette({ port, hasExited = () => false }) {
  let socket = null;
  for (let attempt = 0; socket === null; attempt += 1) {
    if (hasExited()) throw new Error("Firefox stopped before Marionette started");
    if (attempt > 150) throw new Error(`Marionette did not answer on port ${port} in 30 s`);
    socket = await new Promise((resolve) => {
      const candidate = net.connect(port, "127.0.0.1");
      candidate.once("connect", () => resolve(candidate));
      candidate.once("error", () => resolve(null));
    });
    if (socket === null) await sleep(200);
  }

  // A message is `<length in bytes>:<json>`. The first one is the greeting of the server, the others
  // are `[1, id, error, result]`, the answer to the command with that id.
  let pending = Buffer.alloc(0);
  const waiting = new Map();
  let greeted;
  const greeting = new Promise((resolve) => {
    greeted = resolve;
  });
  socket.on("data", (chunk) => {
    pending = Buffer.concat([pending, chunk]);
    for (;;) {
      const colon = pending.indexOf(0x3a);
      if (colon < 0) return;
      const length = Number(pending.subarray(0, colon).toString("utf8"));
      if (pending.length < colon + 1 + length) return;
      const message = JSON.parse(pending.subarray(colon + 1, colon + 1 + length).toString("utf8"));
      pending = pending.subarray(colon + 1 + length);
      if (!Array.isArray(message)) {
        greeted(message);
      } else if (message[0] === 1 && waiting.has(message[1])) {
        const { resolve, reject } = waiting.get(message[1]);
        waiting.delete(message[1]);
        if (message[2]) reject(new Error(JSON.stringify(message[2])));
        else resolve(message[3]);
      }
    }
  });
  socket.on("error", () => {});

  let nextId = 1;
  const command = (name, params = {}) => {
    const id = nextId++;
    const body = JSON.stringify([0, id, name, params]);
    return new Promise((resolve, reject) => {
      waiting.set(id, { resolve, reject });
      socket.write(`${Buffer.byteLength(body)}:${body}`);
    });
  };

  try {
    await greeting;
    await command("WebDriver:NewSession", { capabilities: { alwaysMatch: {} } });
  } catch (error) {
    socket.destroy();
    throw error;
  }

  const run = async (context, script, args) => {
    await command("Marionette:SetContext", { value: context });
    const answer = await command("WebDriver:ExecuteScript", { script, args, ...(context === "chrome" ? { sandbox: "system" } : {}) });
    return answer.value;
  };
  const chrome = (script, args = []) => run("chrome", script, args);

  return {
    command,
    content: (script, args = []) => run("content", script, args),
    chrome,
    // The value of a preference of the running browser, or null when it has none.
    getPref: (name) =>
      chrome(
        `const name = arguments[0];
         switch (Services.prefs.getPrefType(name)) {
           case Services.prefs.PREF_BOOL: return Services.prefs.getBoolPref(name);
           case Services.prefs.PREF_INT: return Services.prefs.getIntPref(name);
           case Services.prefs.PREF_STRING: return Services.prefs.getStringPref(name);
           default: return null;
         }`,
        [name],
      ),
    // The notification of the network link service. `kind` is "changed", "up", "down" or "unknown".
    // On macOS the service sends "changed" when the IP configuration of a service is published
    // again, and "up" or "down" when the reachability of the default route changes.
    sendNetworkChange: (kind = "changed") =>
      chrome('Services.obs.notifyObservers(null, "network:link-status-changed", arguments[0]); return true;', [kind]),
    // The messages of the browser console (script errors and warnings included) that match `pattern`.
    consoleLines: (pattern) =>
      chrome(
        "const re = new RegExp(arguments[0], arguments[1]); return Services.console.getMessageArray().map((m) => m.message).filter((text) => re.test(text));",
        [pattern.source, pattern.flags],
      ),
    // Loads `url` in the one tab and returns when the page has loaded. Only for a Firefox of its own.
    navigate: async (url) => {
      await command("Marionette:SetContext", { value: "content" });
      await command("WebDriver:Navigate", { url });
    },
    close: () => socket.destroy(),
  };
}

// Starts a Firefox of its own with a new profile and opens a Marionette session.
//   prefs: more preferences for the profile. A value here wins over the defaults below.
// Returns what `connectMarionette` returns, and `stop()`, which ends Firefox and removes the profile.
export async function startFirefox({ prefs = {} } = {}) {
  const port = await freePort();
  const profile = fs.mkdtempSync(path.join(os.tmpdir(), "aiia-firefox-profile-"));
  const all = {
    "marionette.port": port,
    "app.update.auto": false,
    "app.update.enabled": false,
    "browser.shell.checkDefaultBrowser": false,
    "datareporting.policy.dataSubmissionEnabled": false,
    "toolkit.telemetry.reportingpolicy.firstRun": false,
    "network.captive-portal-service.enabled": false,
    "network.connectivity-service.enabled": false,
    "browser.startup.page": 0,
    ...prefs,
  };
  fs.writeFileSync(
    path.join(profile, "user.js"),
    Object.entries(all)
      .map(([name, value]) => `user_pref(${JSON.stringify(name)}, ${JSON.stringify(value)});`)
      .join("\n") + "\n",
  );
  const child = spawn(firefoxBinary(), ["--marionette", "--remote-allow-system-access", "--headless", "--no-remote", "--profile", profile], {
    stdio: "ignore",
  });
  let exited = false;
  child.on("exit", () => {
    exited = true;
  });
  let session = null;
  const stop = async () => {
    session?.close();
    child.kill("SIGKILL");
    await sleep(300);
    fs.rmSync(profile, { recursive: true, force: true, maxRetries: 5, retryDelay: 200 });
  };
  try {
    session = await connectMarionette({ port, hasExited: () => exited });
  } catch (error) {
    await stop();
    throw error;
  }
  return { ...session, stop };
}
