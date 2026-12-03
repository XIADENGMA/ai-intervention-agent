// Records the rules of `static/js/notification-manager.js` that need no browser: what a new-task
// event says, the fallback toast, the test result, the custom sound rules, the record of fallback
// events and the built-in chime. Each case runs the real function in a Node `vm` with the few
// stubs it touches. The Rust replay is `crates/aiia-ui-core/tests/vectors_ui_notify_rules.rs`.
//
// Numbers that JSON cannot carry (NaN, the infinities) are written as the strings "NaN",
// "Infinity" and "-Infinity", and read back by `revive`.
//
// Output: contract/vectors/ui_notify_rules.json.
//
//     node tools/golden/js/ui_notify_rules.mjs

import fs from "node:fs";
import path from "node:path";
import vm from "node:vm";
import { PAGE_JS, memoryStorage, rng, trickyStrings, writeVectors } from "./_util.mjs";

const NOW = 1_700_000_000_000;
const DAY = 24 * 60 * 60 * 1000;
const noop = () => {};

const revive = (x) => (x === "NaN" ? NaN : x === "Infinity" ? Infinity : x === "-Infinity" ? -Infinity : x);
// A number that JSON can write, or its text. Numbers from 2^53 up are written as text, because
// Rust and JavaScript print an exponent in different ways.
const wire = (x) =>
  Number.isNaN(x) || !Number.isFinite(x) || Math.abs(x) >= 2 ** 53 ? String(x) : x;

// `atob` as the HTML standard writes it ("forgiving-base64 decode"). Node's own `atob` agrees on
// every input below, and the recorder checks that, but a browser is the oracle, so the standard
// is what the recorder runs.
function standardAtob(input) {
  let data = String(input).replace(/[\t\n\f\r ]/g, "");
  if (data.length % 4 === 0) data = data.replace(/==?$/, "");
  if (data.length % 4 === 1 || /[^A-Za-z0-9+/]/.test(data)) {
    throw new Error("InvalidCharacterError");
  }
  const alphabet = "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
  let out = "";
  let buffer = 0;
  let bits = 0;
  for (const ch of data) {
    buffer = (buffer << 6) | alphabet.indexOf(ch);
    bits += 6;
    if (bits >= 8) {
      bits -= 8;
      out += String.fromCharCode((buffer >> bits) & 0xff);
      buffer &= (1 << bits) - 1;
    }
  }
  return out;
}

const FIXED_DATE = class extends Date {
  static now() {
    return NOW;
  }
};

function makeWorld(extra = {}) {
  const logs = [];
  const writes = [];
  const storage = memoryStorage();
  const wrapped = {
    getItem: (key) => storage.getItem(key),
    setItem: (key, value) => {
      writes.push(["set", key, String(value)]);
      storage.setItem(key, value);
    },
    removeItem: (key) => {
      writes.push(["remove", key]);
      storage.removeItem(key);
    },
  };
  const record = (level) => (...args) => {
    if (level === "warn" || level === "error") logs.push({ level, text: String(args[0]) });
  };
  const fakeConsole = { debug: noop, log: noop, info: noop, warn: record("warn"), error: record("error") };
  const sandbox = {
    console: fakeConsole,
    setTimeout,
    clearTimeout,
    setInterval,
    clearInterval,
    localStorage: wrapped,
    Date: FIXED_DATE,
    atob: standardAtob,
    Blob: class {
      constructor(parts) {
        this.size = Buffer.byteLength(parts.join(""), "utf8");
      }
    },
    navigator: { userAgent: "Rules/1.0" },
    document: { hidden: true, title: "", hasFocus: () => false, addEventListener: noop, removeEventListener: noop },
    ...extra,
  };
  sandbox.window = sandbox;
  sandbox.globalThis = sandbox;
  sandbox.location = { href: "http://localhost/", hostname: "localhost", origin: "http://localhost" };
  const context = vm.createContext(sandbox);
  const file = path.join(PAGE_JS, "notification-manager.js");
  vm.runInContext(fs.readFileSync(file, "utf8"), context, { filename: file });
  const NotificationManager = vm.runInContext("NotificationManager", context);
  return { context, sandbox, logs, writes, storage, manager: new NotificationManager(), NotificationManager };
}

// A page where the browser has no Notification API: the constructor reads `window` only.
const tricky = trickyStrings(515, 40, 20);

// ---- summarize -------------------------------------------------------------------------------

function summarizeCases() {
  const r = rng(77);
  const world = makeWorld();
  const raws = [
    "",
    " ",
    "\n\t ",
    "plain",
    "  padded  ",
    "two\n\nlines\r\nand\ttab",
    "a\u00a0b\u3000c\ufeffd\u2028e",
    "\u0085kept\u0085",
    "\u200bzero width\u200b",
    "x".repeat(99),
    "x".repeat(100),
    "x".repeat(101),
    "x".repeat(150),
    `${"x".repeat(98)}  `,
    `  ${"x".repeat(98)}`,
    `${"x ".repeat(60)}`,
    `${"x".repeat(97)}\n\n\n`,
    "😀".repeat(99),
    "😀".repeat(100),
    "😀".repeat(101),
    `${"a".repeat(99)}😀`,
    `${"a".repeat(98)}😀b`,
    "e\u0301".repeat(60),
    "中文".repeat(50),
    "中文".repeat(51),
    ...tricky,
  ];
  for (let i = 0; i < 60; i += 1) {
    const length = r.int(90, 110);
    let text = "";
    for (let j = 0; j < length; j += 1) text += r.pick(["a", "b", " ", "\n", "😀", "中", "\u00a0", "\t"]);
    raws.push(text);
  }
  return raws.map((raw) => ({ raw, want: world.NotificationManager.summarizeNewTask(raw) }));
}

// ---- new tasks -------------------------------------------------------------------------------

async function newTaskCases() {
  const cases = [];
  const counts = [undefined, 0, 1, 2, 3, 2.8, 0.4, -1, -0.5, 1e21, 1e300, "NaN", "Infinity", "-Infinity", 7];
  const idLists = [[], ["a"], ["a", "b"], ["", "b"], ["", ""], ["x", "", "y", "z"], ["task-1"], ["t".repeat(30)]];
  const summaries = ["", "what next?", "  spaced \n out  ", "x".repeat(150), "😀".repeat(100), "   "];
  const titles = [undefined, "", "Custom", "标题"];
  for (const count of counts) {
    for (const ids of idLists) {
      const summary = summaries[(cases.length * 7) % summaries.length];
      const title = titles[cases.length % titles.length];
      cases.push({ count, ids, summary, title });
    }
  }
  // A single request with each kind of summary, and several with a summary that must be ignored.
  for (const summary of summaries) {
    cases.push({ count: 1, ids: ["only"], summary });
    cases.push({ count: 1, ids: [], summary });
    cases.push({ count: 2, ids: ["a", "b"], summary });
  }
  const out = [];
  for (const input of cases) {
    const world = makeWorld({ document: { hidden: false, hasFocus: () => true, title: "" } });
    world.sandbox.showNewTaskVisualHint = noop;
    let played = 0;
    world.manager.playSound = async () => {
      played += 1;
    };
    const event = {
      count: revive(input.count),
      taskIds: input.ids,
      summary: input.summary,
    };
    if (input.title !== undefined) event.title = input.title;
    const result = await world.manager.notifyNewTasks(event);
    out.push({
      input,
      want: result === null ? null : { title: result.title, message: result.message, count: wire(result.count), task_ids: result.taskIds },
      played,
    });
  }
  return out;
}

// ---- test result -----------------------------------------------------------------------------

function describeCases() {
  const world = makeWorld();
  const entry = (type, success, hint) => {
    const item = { type, success };
    if (hint !== undefined) item.hint = hint;
    return item;
  };
  const lists = [
    [],
    [entry("web", true)],
    [entry("web", false)],
    [entry("web", false, "Allow notifications")],
    [entry("web", false, "")],
    [entry("web", true), entry("sound", true)],
    [entry("web", false), entry("sound", true)],
    [entry("web", false, "Use HTTPS"), entry("sound", true)],
    [entry("sound", true)],
    [entry("sound", false)],
    [entry("sound", true), entry("web", false, "late web")],
    [entry("sound", false), entry("web", true)],
    [entry("web", false, "first"), entry("web", true)],
    [entry("web", true), entry("web", false, "second")],
  ];
  return lists.map((results) => ({ results, want: world.manager.describeTestResult(results) }));
}

// ---- fallback toast --------------------------------------------------------------------------

function fallbackCases() {
  const hints = [
    "",
    "Permission was denied.",
    "Permissions are off, open the settings",
    "需要允许通知",
    "混合 mixed 文本",
    "status.notifFallbackPermDenied",
    "status.notifFallbackUnsupported extra",
    "Ends with a stop.",
    "  ",
    "x",
  ];
  const leads = [
    ["Title", "Message"],
    ["Title", "Message."],
    ["Title", "Message!"],
    ["Title", "Message?"],
    ["Title", "消息。"],
    ["Title", "消息！"],
    ["Title", "消息？"],
    ["Title", "wait…"],
    ["Title", "line\n"],
    ["Title", "line. \n"],
    ["Title", " "],
    ["", ""],
    ["", "bare"],
    ["标题", "正文"],
    ["T", "m\u00a0"],
    ["T", "m\u3000"],
    ["T", "m\ufeff"],
    ["T", "end 😀"],
    ["T", "m\u2026 "],
    ...tricky.slice(0, 12).map((text) => ["Tricky", text]),
  ];
  const reasons = ["permission_denied", "permission_default", "permission_disabled", "unsupported", "insecure_context"];
  const out = [];
  let n = 0;
  for (const [title, message] of leads) {
    for (const hint of hints) {
      const reason = reasons[n % reasons.length];
      n += 1;
      const statuses = [];
      const world = makeWorld({
        showStatus: (text, kind) => statuses.push([text, kind]),
      });
      world.sandbox.AIIA_I18N = { t: () => hint };
      world.manager.isSupported = true;
      world.manager.permission = "granted";
      world.manager.flashTitle = noop;
      world.manager.recordFallbackEvent = noop;
      world.manager.showInPageNotification = noop;
      world.manager.showFallbackNotification(title, message, { reason });
      out.push({ title, message, hint, toast: statuses[0][0], kind: statuses[0][1], reason_hint: world.manager._lastFallback.hint });
    }
  }
  // A reason without a hint key says nothing more.
  for (const reason of ["system_notification_failed", "show_notification_exception"]) {
    const statuses = [];
    const world = makeWorld({ showStatus: (text, kind) => statuses.push([text, kind]) });
    world.sandbox.AIIA_I18N = { t: () => "never asked" };
    world.manager.isSupported = true;
    world.manager.permission = "granted";
    world.manager.flashTitle = noop;
    world.manager.recordFallbackEvent = noop;
    world.manager.showFallbackNotification("T", "M", { reason });
    out.push({ title: "T", message: "M", hint: null, reason, toast: statuses[0][0], kind: statuses[0][1], reason_hint: world.manager._lastFallback.hint });
  }
  return out;
}

// ---- timeout, electron -----------------------------------------------------------------------

function timeoutCases() {
  const world = makeWorld();
  const values = [0, 1, 5000, 4999.9, 0.5, -1, -0.5, -0, 1e9, 3000.7, "NaN", "Infinity", "-Infinity", 2 ** 52];
  return values.map((timeout) => ({
    timeout,
    want: wire(world.manager._getInPageNotificationTimeoutMs({ timeout: revive(timeout) })),
  }));
}

function electronCases() {
  const agents = [
    "Mozilla/5.0 Electron/28.0.0 Safari/537.36",
    "electron/1",
    "ELECTRON/1",
    "xElectron/1",
    "x Electron/1",
    "_Electron/1",
    "9Electron/1",
    "(Electron/1)",
    "-Electron/1",
    "éElectron/1",
    "中Electron/1",
    "Electron",
    "Electron/",
    "Electron /1",
    "Mozilla/5.0 Chrome/120 Safari/537.36",
    "",
    "EleCtroN/1.2",
    "ſElectron/1",
    "Electron/1 Electron/2",
    "aElectron/1 Electron/2",
    "aElectron/1 aElectron/2",
    ...tricky,
  ];
  return agents.map((agent) => {
    const world = makeWorld({ navigator: { userAgent: agent } });
    return { agent, want: world.manager.isElectronHost() };
  });
}

// ---- custom sound ----------------------------------------------------------------------------

function extensionCases() {
  const world = makeWorld();
  const ext = vm.runInContext("customSoundExtension", world.context);
  const names = [
    "a.mp3",
    "a.MP3",
    ".mp3",
    "a",
    "",
    "a.",
    "a.b.WAV",
    "dir.d/file",
    "x.tar.gz",
    "..",
    "a..",
    "ding.M4A",
    "ä.ÉX",
    "İ.İ",
    "😀.ogg",
    ...tricky,
  ];
  return names.map((name) => ({ name, want: ext(name) }));
}

async function fileCases() {
  const types = ["audio/mpeg", "AUDIO/WAV", "audio/x-m4a", "video/mp4", "audio/vnd.wave", "", "text/plain", "audio/mp3", "audio/ogg; codecs=opus", "İ"];
  const names = ["ding.mp3", "ding.txt", "ding.M4A", "ding", ".mp3", "ding.opus", "ding.aac", "ding.mp4", "x.tar.WAV", ""];
  const sizes = [0, 1, 700 * 1024 - 1, 700 * 1024, 700 * 1024 + 1, 1e9, 1.5];
  const out = [];
  let n = 0;
  for (const type of types) {
    for (const name of names) {
      const size = sizes[n % sizes.length];
      n += 1;
      out.push({ name, type, size });
    }
  }
  for (const size of sizes) out.push({ name: "ding.mp3", type: "audio/mpeg", size });
  const cases = [];
  for (const file of out) {
    const world = makeWorld();
    world.sandbox.FileReader = class {
      readAsDataURL() {
        this.onerror?.();
      }
    };
    const result = await world.manager.saveCustomSoundFromFile(file);
    cases.push({ file, want: result, writes: world.writes });
  }
  return cases;
}

function base64Cases() {
  const r = rng(909);
  const world = makeWorld();
  const decode = vm.runInContext("customSoundBytes", world.context);
  const toBase64 = (bytes) => Buffer.from(bytes).toString("base64");
  const uris = [];
  for (let length = 0; length <= 12; length += 1) {
    const bytes = Array.from({ length }, () => r.int(0, 255));
    const body = toBase64(bytes);
    uris.push(`data:audio/wav;base64,${body}`);
    uris.push(`data:audio/wav;base64,${body.replace(/=+$/, "")}`);
    uris.push(`data:audio/wav;base64,${body.replace(/(.{3})/g, "$1 ")}`);
    uris.push(`data:audio/wav;base64,${body.replace(/(.{2})/g, "$1\n")}`);
    uris.push(`data:audio/wav;base64,\t${body}\r\n`);
    uris.push(`data:audio/wav;base64,${body}=`);
    uris.push(`data:audio/wav;base64,${body}==`);
    uris.push(`data:audio/wav;base64,${body}===`);
    uris.push(`data:audio/wav;base64,${body}A`);
  }
  uris.push(
    "data:audio/wav;BASE64,QUJD",
    "data:audio/wav;Base64,QUJD",
    "data:;base64,QUJD",
    "data:base64,QUJD",
    "data:audio/wav;base64;x,QUJD",
    "data:audio/wav;charset=x;base64,QUJD",
    "data:audio/wav,QUJD",
    "DATA:audio/wav;base64,QUJD",
    " data:audio/wav;base64,QUJD",
    "data:audio/wav;base64",
    "data:audio/wav;base64,",
    "data:audio/wav;base64,,QUJD",
    "data:audio/wav;base64,QU,JD",
    "data:audio/wav;base64,QUJD\u00a0",
    "data:audio/wav;base64,Q\u0000UJD",
    "data:audio/wav;base64,QUJ\u000bD",
    "data:audio/wav;base64,QUJ\u000cD",
    "data:audio/wav;base64,\u00e9UJD",
    "data:audio/wav;base64,QUJD😀",
    "data:audio/wav;base64,-_-_",
    "data:audio/wav;base64,+/+/",
    "data:audio/wav;base64,Zg==",
    "data:audio/wav;base64,Zg=",
    "data:audio/wav;base64,Zg",
    "data:audio/wav;base64,Z",
    "data:audio/wav;base64,Zm9vYg==",
    "data:audio/wav;base64,Zm9vYg",
    "data:audio/wav;base64,=",
    "data:audio/wav;base64,==",
    "data:audio/wav;base64,A===",
    "data:audio/wav;base64,AA==AA==",
    "data:audio/wav;base64,QQ== ",
    "",
    "data:",
    "plain text",
    ...tricky.map((text) => `data:audio/wav;base64,${text}`),
    ...tricky.slice(0, 10),
  );
  const nodeAtob = globalThis.atob;
  return uris.map((uri) => {
    let bytes = null;
    try {
      bytes = Buffer.from(decode(uri)).toString("hex");
    } catch {
      bytes = null;
    }
    const payload = uri.slice(uri.indexOf(",") + 1);
    if (bytes !== null || uri.startsWith("data:")) {
      let node = null;
      try {
        node = Buffer.from(nodeAtob(payload), "latin1").toString("hex");
      } catch {
        node = null;
      }
      if (bytes !== null && node !== bytes && /;base64,/i.test(uri)) {
        throw new Error(`Node atob disagrees with the standard on ${JSON.stringify(uri)}`);
      }
    }
    return { uri, want: bytes };
  });
}

function metaCases() {
  const raws = [
    null,
    "",
    "not json",
    "null",
    "0",
    "5",
    "true",
    '"text"',
    "[]",
    "[1,2]",
    "{}",
    '{"name":"ding.mp3","mime":"audio/mpeg","size":1234,"uploadedAt":1,"dataUri":"data:x"}',
    '{"name":"","mime":"","size":0}',
    '{"name":0,"mime":null,"size":"12"}',
    '{"name":5,"mime":true,"size":true}',
    '{"name":false,"mime":false,"size":false}',
    '{"name":{"a":1},"mime":[1,2],"size":[3]}',
    '{"name":["a","b"],"mime":{},"size":{}}',
    '{"name":"x","size":"abc"}',
    '{"name":"x","size":" 42 "}',
    '{"name":"x","size":"0x10"}',
    '{"name":"x","size":1.5}',
    '{"name":"x","size":-7}',
    '{"name":"x","size":1e21}',
    '{"name":"x","size":null}',
    '{"size":[]}',
    '{"size":[[4]]}',
    '{"name":"\u4e2d\u6587.mp3","mime":"audio/mpeg","size":99}',
  ];
  return raws.map((raw) => {
    const world = makeWorld();
    if (raw !== null) world.storage.setItem("aiia.notif.customSound.v1", raw);
    const meta = world.manager.getCustomSoundMeta();
    return {
      raw,
      want: meta === null ? null : { name: meta.name, mime: meta.mime, size: wire(meta.size) },
      has: world.manager.hasCustomSound(),
    };
  });
}

async function storedCases() {
  const raws = [
    null,
    "",
    "not json",
    "null",
    "0",
    '"text"',
    "[]",
    "{}",
    '{"dataUri":5}',
    '{"dataUri":null}',
    '{"dataUri":""}',
    '{"dataUri":"data:audio/wav;base64,QUJD"}',
    '{"dataUri":"data:audio/wav;base64,QUJD","name":"x"}',
    '{"name":"x"}',
    '{"dataUri":["a"]}',
  ];
  const out = [];
  for (const raw of raws) {
    const world = makeWorld();
    const decoded = [];
    world.manager.audioContext = {
      decodeAudioData: async (bytes) => {
        decoded.push(Buffer.from(bytes).toString("hex"));
        return { duration: 1 };
      },
    };
    if (raw !== null) world.storage.setItem("aiia.notif.customSound.v1", raw);
    const loaded = await world.manager.loadCustomSoundFromStorage();
    out.push({
      raw,
      want: {
        loaded,
        removed: world.writes.some(([op]) => op === "remove"),
        warned: world.logs.map((entry) => entry.text),
        decoded,
      },
    });
  }
  return out;
}

async function storedTextCases() {
  const files = [
    { name: "ding.mp3", type: "audio/mpeg", size: 1234, dataUri: "data:audio/mpeg;base64,QUJD" },
    { name: "", type: "AUDIO/WAV", size: 0, dataUri: "data:audio/wav;base64,QUJD" },
    { name: "x.opus", type: "", size: 1.5, dataUri: "data:;base64,QUJD" },
    { name: "中文 \"quoted\"\n.wav", type: "audio/wav", size: 700 * 1024, dataUri: "data:audio/wav;base64,Zg==" },
    { name: "tab\t.flac", type: "audio/flac", size: 99, dataUri: "data:audio/flac;base64,QUJD" },
  ];
  const out = [];
  for (const file of files) {
    for (const duration of [0.5, 30]) {
      const world = makeWorld();
      world.sandbox.FileReader = class {
        readAsDataURL() {
          this.result = file.dataUri;
          this.onload?.();
        }
      };
      world.manager.audioContext = { decodeAudioData: async () => ({ duration }) };
      const result = await world.manager.saveCustomSoundFromFile({ name: file.name, type: file.type, size: file.size });
      out.push({
        file,
        duration,
        want: { result, stored: world.storage.getItem("aiia.notif.customSound.v1"), writes: world.writes.length },
      });
    }
  }
  return out;
}

async function volumeCases() {
  const volumes = [0, 0.3, 0.8, 1, 1.5, -1, -0, 0.5, 100, "NaN", "Infinity", "-Infinity", 1e-9];
  const out = [];
  for (const volume of volumes) {
    const world = makeWorld();
    const gains = [];
    const gainNode = { gain: { set value(v) { gains.push(v); } }, connect: noop };
    const source = { connect: noop, addEventListener: noop, start: noop };
    world.manager.audioContext = {
      state: "running",
      createBufferSource: () => source,
      createGain: () => gainNode,
      destination: {},
    };
    world.manager.audioBuffers.set("default", {});
    world.manager.updateConfig({ soundVolume: revive(volume) });
    await world.manager.playSound();
    out.push({ volume, want: gains.map(wire) });
  }
  return out;
}

// ---- fallback events -------------------------------------------------------------------------

function eventsCases() {
  const r = rng(31337);
  const stamp = (ageMs, extra = {}) => ({ type: "audio", data: { reason: "x" }, timestamp: NOW - ageMs, userAgent: "UA", url: "http://x/", ...extra });
  const lists = [
    [],
    [stamp(1000)],
    [stamp(8 * DAY)],
    [stamp(6 * DAY), stamp(2 * DAY), stamp(1000)],
    [stamp(7 * DAY)],
    [stamp(7 * DAY - 1)],
    [stamp(DAY)],
    [stamp(DAY - 1)],
    [stamp(DAY + 1)],
    [stamp(-5000)],
    Array.from({ length: 49 }, (_, i) => stamp(1000 + i)),
    Array.from({ length: 50 }, (_, i) => stamp(1000 + i, { type: `n${i}` })),
    Array.from({ length: 70 }, (_, i) => stamp(60_000 * (70 - i), { type: `n${i}` })),
    Array.from({ length: 30 }, (_, i) => stamp(2 * DAY + i, { type: `old${i}` })),
    [stamp(1000), null, stamp(2000)],
    [null],
    [1, "two", true, [3], stamp(1000)],
    [{ timestamp: "1699999999999" }, { timestamp: String(NOW + 5) }, { timestamp: true }, { timestamp: null }, { timestamp: [NOW + 7] }, { timestamp: {} }, { timestamp: "abc" }, { timestamp: NOW + 9 }],
    [{ timestamp: [] }, { timestamp: [[]] }, { timestamp: " " }, { timestamp: 0 }],
    [{ nothing: 1 }, {}, stamp(500)],
    [{ timestamp: NOW - 7 * DAY + 1 }, { timestamp: NOW - 7 * DAY }, { timestamp: NOW - 7 * DAY - 1 }],
  ];
  const stored = [
    ...lists.map((list) => JSON.stringify(list)),
    null,
    "",
    "not json",
    "{}",
    '{"timestamp":1}',
    "null",
    "0",
    '"text"',
    "[",
  ];
  const kinds = [
    ["notification", { title: "T", message: "M", reason: "permission_denied" }],
    ["audio", { reason: "audio_locked", soundName: "default" }],
    ["audio", { reason: "resume_failed", error: "boom", soundName: "custom" }],
  ];
  const out = [];
  stored.forEach((text, index) => {
    const [kind, data] = kinds[index % kinds.length];
    const world = makeWorld();
    if (text !== null) world.storage.setItem("ai-intervention-fallback-events", text);
    world.writes.length = 0;
    world.manager.recordFallbackEvent(kind, data);
    out.push({
      op: "record",
      stored: text,
      kind,
      data,
      want: { writes: world.writes, warns: world.logs.map((entry) => `${entry.level}: ${entry.text}`) },
    });
    const prune = makeWorld();
    if (text !== null) prune.storage.setItem("ai-intervention-fallback-events", text);
    prune.writes.length = 0;
    prune.manager.cleanupLocalStorage();
    out.push({
      op: "prune",
      stored: text,
      want: { writes: prune.writes, warns: prune.logs.map((entry) => `${entry.level}: ${entry.text}`) },
    });
  });
  void r;
  return out;
}

function sizeCases() {
  const sizes = [0, 1, 1024, 100 * 1024 - 1, 100 * 1024, 100 * 1024 + 1, 102528, 102656, 102784, 103424, 150_000, 1_000_000, 1_048_576, 1_572_864];
  const out = [];
  for (const bytes of sizes) {
    const world = makeWorld();
    world.storage.setItem("k", "x".repeat(bytes));
    world.manager.monitorLocalStorageUsage("k");
    out.push({ bytes, ascii: true, want: world.logs.map((entry) => entry.text) });
  }
  // Multi-byte text counts in bytes, not in characters.
  for (const chars of [34_000, 34_134, 34_133, 51_201, 51_200]) {
    const world = makeWorld();
    world.storage.setItem("k", "中".repeat(chars));
    world.manager.monitorLocalStorageUsage("k");
    out.push({ bytes: chars * 3, ascii: false, want: world.logs.map((entry) => entry.text) });
  }
  return out;
}

// ---- the chime ---------------------------------------------------------------------------------

function chimeCases() {
  const out = [];
  for (const sampleRate of [8000, 11025, 16000, 22050, 24000, 32000, 44100, 48000, 88200, 96000]) {
    const world = makeWorld();
    let length = 0;
    let data = null;
    world.manager.audioContext = {
      sampleRate,
      createBuffer: (channels, len, rate) => {
        length = len;
        data = new Float32Array(len);
        return { getChannelData: () => data, rate, channels };
      },
    };
    world.manager._createSynthNotificationBuffer();
    let hash = 0x811c9dc5;
    const view = new DataView(data.buffer);
    for (let i = 0; i < data.length; i += 1) {
      const bits = view.getUint32(i * 4, true);
      for (let b = 0; b < 4; b += 1) {
        hash ^= (bits >>> (8 * b)) & 0xff;
        hash = Math.imul(hash, 0x01000193) >>> 0;
      }
    }
    out.push({
      sample_rate: sampleRate,
      length,
      head: Array.from(data.slice(0, 6)),
      tail: Array.from(data.slice(-3)),
      fnv: hash,
    });
  }
  return out;
}

const vectors = {
  source: "static/js/notification-manager.js (rules without a browser)",
  now: NOW,
  summarize: summarizeCases(),
  new_tasks: await newTaskCases(),
  describe: describeCases(),
  fallback: fallbackCases(),
  timeout: timeoutCases(),
  electron: electronCases(),
  extension: extensionCases(),
  files: await fileCases(),
  base64: base64Cases(),
  meta: metaCases(),
  stored: await storedCases(),
  stored_text: await storedTextCases(),
  volume: await volumeCases(),
  events: eventsCases(),
  size: sizeCases(),
  chime: chimeCases(),
};

writeVectors("ui_notify_rules", vectors);
