// Records `static/js/ios_a2hs_hint.js`: which browsers get the hint, when it counts as dismissed,
// what a dismissal writes. Each case loads the real script into a Node `vm` with a fake page.
// The Rust replay is `crates/aiia-ui-core/tests/vectors_ui_ios_hint.rs`.
//
// Output: contract/vectors/ui_ios_hint.json.
//
//     node tools/golden/js/ui_ios_hint.mjs

import fs from "node:fs";
import path from "node:path";
import vm from "node:vm";
import { PAGE_JS, memoryStorage, rng, trickyStrings, writeVectors } from "./_util.mjs";

const NOW = 1_700_000_000_000;
const noop = () => {};

const FIXED_DATE = class extends Date {
  static now() {
    return NOW;
  }
};

// Load the script with `readyState` "loading", so that it only waits for DOMContentLoaded, and
// hand back its test hook.
function loadHint({ navigator, storage = memoryStorage(), flag } = {}) {
  const writes = [];
  const wrapped = {
    getItem: (key) => storage.getItem(key),
    setItem: (key, value) => {
      if (storage.blocked) throw new Error("blocked");
      writes.push([key, String(value)]);
      storage.setItem(key, value);
    },
    removeItem: (key) => storage.removeItem(key),
  };
  const sandbox = {
    console,
    setTimeout: noop,
    clearTimeout: noop,
    localStorage: wrapped,
    Date: FIXED_DATE,
    navigator: navigator ?? { userAgent: "", platform: "", maxTouchPoints: 0 },
    document: { readyState: "loading", addEventListener: noop },
    fetch: () => Promise.resolve({}),
  };
  sandbox.window = sandbox;
  sandbox.globalThis = sandbox;
  if (flag !== undefined) sandbox.AIIA_IOS_A2HS_DISMISSED = flag;
  const context = vm.createContext(sandbox);
  const file = path.join(PAGE_JS, "ios_a2hs_hint.js");
  vm.runInContext(fs.readFileSync(file, "utf8"), context, { filename: file });
  return { hook: sandbox.__iosA2hsInternal, sandbox, writes, storage };
}

function agentCases() {
  const r = rng(2468);
  const tokens = [
    "iPhone", "IPAD", "ipod", "iPad", "Safari", "SAFARI", "safari", "CriOS", "FxiOS", "EdgiOS", "OPiOS", "crios",
    "Mac OS X", "Macintosh", "Version/17.0", "Mobile/15E148", "Android", "Chrome/120", "\u0130phone", "\u017fafari",
    "Windows", "Linux", "iphone os 17", "Edg/120", "OPR/100", "Firefox/120",
  ];
  const known = [
    "Mozilla/5.0 (iPhone; CPU iPhone OS 17_0 like Mac OS X) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/17.0 Mobile/15E148 Safari/604.1",
    "Mozilla/5.0 (iPad; CPU OS 17_0 like Mac OS X) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/17.0 Mobile/15E148 Safari/604.1",
    "Mozilla/5.0 (iPod touch; CPU iPhone OS 15_0 like Mac OS X) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/15.0 Mobile/15E148 Safari/604.1",
    "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/17.0 Safari/605.1.15",
    "Mozilla/5.0 (iPhone; CPU iPhone OS 17_0 like Mac OS X) AppleWebKit/605.1.15 (KHTML, like Gecko) CriOS/120.0 Mobile/15E148 Safari/604.1",
    "Mozilla/5.0 (iPhone; CPU iPhone OS 17_0 like Mac OS X) AppleWebKit/605.1.15 (KHTML, like Gecko) FxiOS/120.0 Mobile/15E148 Safari/605.1.15",
    "Mozilla/5.0 (iPhone; CPU iPhone OS 17_0 like Mac OS X) AppleWebKit/605.1.15 (KHTML, like Gecko) EdgiOS/120.0 Version/17.0 Mobile/15E148 Safari/604.1",
    "Mozilla/5.0 (iPhone; CPU iPhone OS 17_0 like Mac OS X) AppleWebKit/605.1.15 (KHTML, like Gecko) OPiOS/16.0 Version/17.0 Mobile/15E148 Safari/9537.53",
    "Mozilla/5.0 (iPhone; CPU iPhone OS 17_0 like Mac OS X) AppleWebKit/605.1.15 (KHTML, like Gecko) Mobile/15E148",
    "Mozilla/5.0 (Linux; Android 14) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/120.0 Mobile Safari/537.36",
    "",
  ];
  const agents = [...known];
  // Parts that decide the answer (the system, the engine, a browser that wraps it) mixed with noise,
  // so that every branch of the rule is hit by many strings and not by chance.
  for (let i = 0; i < 320; i += 1) {
    const parts = [
      r.pick(["iPhone", "IPAD", "ipod", "Mac OS X", "\u0130phone", ""]),
      r.pick(["Safari", "SAFARI", "safari", "\u017fafari", ""]),
      r.pick(["", "", "", "CriOS", "FxiOS", "EdgiOS", "OPiOS", "crios"]),
      ...Array.from({ length: r.int(0, 2) }, () => r.pick(tokens)),
    ].filter(Boolean);
    for (let j = parts.length - 1; j > 0; j -= 1) {
      const k = r.int(0, j);
      [parts[j], parts[k]] = [parts[k], parts[j]];
    }
    agents.push(parts.join(r.pick([" ", "/", "", ";"])));
  }
  agents.push(...trickyStrings(808, 12, 16));
  const platforms = ["", "MacIntel", "iPhone", "iPad", "MacPPC", "macintel", "Win32"];
  const touches = [0, 1, 2, 5, 10, -1, 1.5];
  const out = [];
  for (const [index, agent] of agents.entries()) {
    const platform = index < known.length ? r.pick(["", "MacIntel", "MacIntel", "iPhone"]) : r.pick(platforms);
    const max = index < known.length ? r.pick([0, 5, 5]) : r.pick(touches);
    out.push({ agent, platform, max_touch_points: max });
  }
  // Each rule of the iPad that asks for the desktop site, on its own.
  const mac = "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/17.0 Safari/605.1.15";
  for (const [platform, max] of [["MacIntel", 0], ["MacIntel", 1], ["MacIntel", 2], ["MacIntel", 5], ["macintel", 5], ["", 5], ["MacIntel", 1.5]]) {
    out.push({ agent: mac, platform, max_touch_points: max });
  }
  return out.map((input) => {
    const { hook } = loadHint({
      navigator: { userAgent: input.agent, platform: input.platform, maxTouchPoints: input.max_touch_points },
    });
    return { ...input, want: hook._isIosSafari() };
  });
}

function storageCases() {
  const raws = [
    null,
    "",
    "x",
    "null",
    "0",
    "true",
    "[]",
    "[true]",
    "{}",
    '{"dismissed":true}',
    '{"dismissed":false}',
    '{"dismissed":"true"}',
    '{"dismissed":1}',
    '{"dismissed":null}',
    '{"Dismissed":true}',
    '{"dismissed":true,"dismissed_at":1700000000000,"schema_version":1}',
    '{"dismissed":false,"dismissed":true}',
    '{"dismissed":true,"dismissed":false}',
    '"dismissed"',
    '{"dismissed":true',
    "  {\"dismissed\":true}  ",
    '{"nested":{"dismissed":true}}',
  ];
  return raws.map((raw) => {
    const storage = memoryStorage();
    if (raw !== null) storage.setItem("aiia.iosA2hsDismissed.v1", raw);
    const { hook } = loadHint({ storage });
    return { raw, want: hook._isDismissed() };
  });
}

function recordCase() {
  const { hook, writes } = loadHint({});
  hook._setDismissed();
  return { now: NOW, writes };
}

writeVectors("ui_ios_hint", {
  source: "static/js/ios_a2hs_hint.js",
  agents: agentCases(),
  storage: storageCases(),
  record: recordCase(),
});
