// Records the whole of `static/js/ios_a2hs_hint.js`: when the banner shows, what it says, and what
// a dismissal does. The sibling `ui_ios_hint.mjs` records the pure rules. This one loads the real
// script into a Node `vm` with a fake page, plays a list of steps and writes the lines that the
// page saw after each step. The Rust replay is `crates/aiia-ui/tests/vectors_ui_ios_banner.rs`.
//
// A line has the keys that the Rust doubles write, and `t` last: the milliseconds since the
// scenario began. A banner line says what a person sees (the four texts), not how the DOM is
// built. The browser test compares the DOM of the Rust page with the DOM of this page.
//
// Output: contract/vectors/ui_ios_banner.json.
//
//     node tools/golden/js/ui_ios_banner.mjs

import fs from "node:fs";
import path from "node:path";
import vm from "node:vm";
import { PAGE_JS, rng, trickyStrings, writeVectors } from "./_util.mjs";

const START = 1_700_000_000_000;
const KEY = "aiia.iosA2hsDismissed.v1";
const PROBE = "__aiia_ios_a2hs_probe__";
const BANNER_ID = "ios-a2hs-hint-banner";
const DISMISS_URL = "/api/system/ios-a2hs-dismiss";

const IPHONE =
  "Mozilla/5.0 (iPhone; CPU iPhone OS 17_0 like Mac OS X) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/17.0 Mobile/15E148 Safari/604.1";
const IPAD =
  "Mozilla/5.0 (iPad; CPU OS 17_0 like Mac OS X) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/17.0 Mobile/15E148 Safari/604.1";
const MAC =
  "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/17.0 Safari/605.1.15";
const CHROME_IOS =
  "Mozilla/5.0 (iPhone; CPU iPhone OS 17_0 like Mac OS X) AppleWebKit/605.1.15 (KHTML, like Gecko) CriOS/120.0 Mobile/15E148 Safari/604.1";
const WEBVIEW =
  "Mozilla/5.0 (iPhone; CPU iPhone OS 17_0 like Mac OS X) AppleWebKit/605.1.15 (KHTML, like Gecko) Mobile/15E148";
const ANDROID =
  "Mozilla/5.0 (Linux; Android 14) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/120.0 Mobile Safari/537.36";

const TITLE_KEY = "page.iosA2hs.title";
const DESC_KEY = "page.iosA2hs.desc";
const LABEL_KEY = "page.iosA2hs.dismissAriaLabel";
const HINT_KEY = "page.iosA2hs.dismissTitle";
const TEXTS = {
  [TITLE_KEY]: "Zum Home-Bildschirm",
  [DESC_KEY]: "Teilen, dann Zum Home-Bildschirm",
  [LABEL_KEY]: "Hinweis schliessen",
  [HINT_KEY]: "Schliessen",
};
const CHINESE_TEXTS = {
  [TITLE_KEY]: "添加到主屏幕",
  [DESC_KEY]: "点击分享，然后选择添加到主屏幕",
  [LABEL_KEY]: "关闭提示",
  [HINT_KEY]: "关闭",
};

// What a scenario may set, and the value when it does not.
const DEFAULTS = {
  userAgent: IPHONE,
  platform: "iPhone",
  maxTouchPoints: 5,
  // `navigator.standalone`: null for a browser that leaves it undefined.
  standalone: null,
  // `matchMedia("(display-mode: standalone)")`: "browser" | "standalone" | "throws" | "absent"
  displayMode: "browser",
  // `window.AIIA_IOS_A2HS_DISMISSED` as the server's template leaves it: null leaves it undefined.
  flag: null,
  // The text under the key of the dismissal in `localStorage`, or null for no entry.
  stored: null,
  // "ok" | "blocked" (every call throws) | "probe_fails" (the write of the probe throws) |
  // "probe_remove_fails" | "read_fails" | "write_fails" (the write of the dismissal throws)
  storage: "ok",
  // The translations of the page, or null for a page that has no `AIIA_I18N`.
  texts: null,
  // Whether `requestAnimationFrame` exists. The script uses a 16 ms timer when it does not.
  frames: true,
  // "ok" | "rejects" | "throws"
  fetch: "ok",
  // An element with the id of the banner that stands in the page before the script runs.
  existing: false,
};

const clone = (value) => JSON.parse(JSON.stringify(value));

class Element {
  constructor(world, tag) {
    this.world = world;
    this.tagName = String(tag).toUpperCase();
    this.id = "";
    this.className = "";
    this.type = "";
    this.children = [];
    this.parentNode = null;
    this.attributes = new Map();
    this.listeners = [];
    this.textContent = "";
    this.innerHTML = "";
    this.classList = {
      add: (name) => {
        if (this.id === BANNER_ID && name === "ios-a2hs-banner--visible") {
          world.push({ e: "banner", op: "visible" });
        }
      },
    };
  }

  setAttribute(name, value) {
    this.attributes.set(name, String(value));
  }

  getAttribute(name) {
    return this.attributes.has(name) ? this.attributes.get(name) : null;
  }

  addEventListener(type, listener) {
    if (type === "click") this.listeners.push(listener);
  }

  appendChild(child) {
    child.parentNode = this;
    this.children.push(child);
    if (this === this.world.body && child.id === BANNER_ID) {
      this.world.banner = child;
      this.world.push({
        e: "banner",
        op: "open",
        title: this.world.find(child, (el) => el.id === "ios-a2hs-title").textContent,
        desc: this.world.find(child, (el) => el.className === "ios-a2hs-banner__desc").textContent,
        label: this.world.find(child, (el) => el.id === "ios-a2hs-hint-dismiss").getAttribute("aria-label"),
        hint: this.world.find(child, (el) => el.id === "ios-a2hs-hint-dismiss").getAttribute("title"),
      });
    }
    return child;
  }

  remove() {
    if (!this.parentNode) return;
    this.parentNode.children = this.parentNode.children.filter((child) => child !== this);
    this.parentNode = null;
    if (this.id === BANNER_ID) this.world.push({ e: "banner", op: "remove" });
  }
}

function makeWorld(spec) {
  const world = {
    now: 0,
    timers: [],
    seq: 0,
    lines: [],
    banner: null,
    flag: spec.flag,
    stored: spec.stored,
    texts: spec.texts === null ? null : clone(spec.texts),
    standalone: spec.standalone,
    push(line) {
      this.lines.push({ ...line, t: this.now });
    },
    find(root, test) {
      const search = (element) => {
        if (test(element)) return element;
        for (const child of element.children) {
          const found = search(child);
          if (found) return found;
        }
        return null;
      };
      const found = search(root);
      if (!found) throw new Error("the banner has no such element");
      return found;
    },
  };

  const body = new Element(world, "body");
  world.body = body;
  if (spec.existing) {
    const standIn = new Element(world, "div");
    standIn.id = BANNER_ID;
    standIn.parentNode = body;
    body.children.push(standIn);
  }
  world.setExisting = (present) => {
    const index = body.children.findIndex((child) => child.id === BANNER_ID && child !== world.banner);
    if (present && index < 0) {
      const standIn = new Element(world, "div");
      standIn.id = BANNER_ID;
      standIn.parentNode = body;
      body.children.push(standIn);
    } else if (!present && index >= 0) {
      body.children.splice(index, 1);
    }
  };

  const document = {
    readyState: "complete",
    body,
    createElement: (tag) => new Element(world, tag),
    getElementById: (id) => body.children.find((child) => child.id === id) ?? null,
    addEventListener() {},
  };

  const mode = spec.storage;
  const fails = (op, key) => {
    if (mode === "blocked") return true;
    if (mode === "probe_fails") return op === "set" && key === PROBE;
    if (mode === "probe_remove_fails") return op === "remove" && key === PROBE;
    if (mode === "read_fails") return op === "get";
    if (mode === "write_fails") return op === "set" && key === KEY;
    return false;
  };
  const items = new Map();
  const localStorage = {
    getItem(key) {
      if (fails("get", key)) throw new Error("blocked");
      if (key === KEY) return world.stored;
      return items.has(key) ? items.get(key) : null;
    },
    setItem(key, value) {
      if (fails("set", key)) throw new Error("blocked");
      if (key === KEY) world.stored = String(value);
      else items.set(key, String(value));
      world.push({ e: "storage", op: "set", key, value: String(value) });
    },
    removeItem(key) {
      if (fails("remove", key)) throw new Error("blocked");
      if (key === KEY) world.stored = null;
      else items.delete(key);
      world.push({ e: "storage", op: "remove", key });
    },
  };

  const navigator = { userAgent: spec.userAgent, platform: spec.platform, maxTouchPoints: spec.maxTouchPoints };
  Object.defineProperty(navigator, "standalone", {
    get: () => (world.standalone === null ? undefined : world.standalone),
  });

  const schedule = (ms, callback) => {
    world.seq += 1;
    world.timers.push({ due: world.now + ms, seq: world.seq, callback });
    return world.seq;
  };

  const FixedDate = class extends Date {
    static now() {
      return START + world.now;
    }
  };

  const sandbox = {
    console,
    document,
    navigator,
    localStorage,
    Date: FixedDate,
    setTimeout: (callback, ms) => schedule(Number(ms) || 0, callback),
    clearTimeout() {},
    fetch(url, init) {
      world.push({ e: "http", method: init.method, url, keepalive: init.keepalive });
      if (spec.fetch === "throws") throw new Error("fetch is not allowed");
      return spec.fetch === "rejects" ? Promise.reject(new Error("offline")) : Promise.resolve({ ok: true });
    },
  };
  sandbox.window = sandbox;
  sandbox.globalThis = sandbox;
  if (spec.frames) sandbox.requestAnimationFrame = (callback) => schedule(16, callback);
  if (spec.displayMode === "standalone") sandbox.matchMedia = () => ({ matches: true });
  if (spec.displayMode === "browser") sandbox.matchMedia = () => ({ matches: false });
  if (spec.displayMode === "throws") {
    sandbox.matchMedia = () => {
      throw new Error("matchMedia is not allowed");
    };
  }
  Object.defineProperty(sandbox, "AIIA_IOS_A2HS_DISMISSED", {
    configurable: true,
    enumerable: true,
    get: () => (world.flag === null ? undefined : world.flag),
    set: (value) => {
      world.flag = value;
      world.push({ e: "window", op: "set", name: "AIIA_IOS_A2HS_DISMISSED", value });
    },
  });
  Object.defineProperty(sandbox, "AIIA_I18N", {
    configurable: true,
    enumerable: true,
    get: () =>
      world.texts === null
        ? undefined
        : { t: (key) => (Object.hasOwn(world.texts, key) ? world.texts[key] : key) },
  });
  world.sandbox = sandbox;
  return world;
}

function load(world) {
  const context = vm.createContext(world.sandbox);
  const file = path.join(PAGE_JS, "ios_a2hs_hint.js");
  vm.runInContext(fs.readFileSync(file, "utf8"), context, { filename: file });
}

// Run the timers that fall due within `ms`, in the order of their time and then of their making.
function advance(world, ms) {
  const target = world.now + ms;
  for (;;) {
    const due = world.timers.filter((timer) => timer.due <= target);
    if (due.length === 0) break;
    due.sort((a, b) => a.due - b.due || a.seq - b.seq);
    const next = due[0];
    world.timers = world.timers.filter((timer) => timer !== next);
    world.now = Math.max(world.now, next.due);
    next.callback();
  }
  world.now = target;
}

function apply(world, step) {
  switch (step.op) {
    case "load":
      load(world);
      break;
    case "advance":
      advance(world, step.ms);
      break;
    case "click":
      if (world.banner) {
        const button = world.find(world.banner, (el) => el.id === "ios-a2hs-hint-dismiss");
        for (const listener of button.listeners) listener({ type: "click" });
      }
      break;
    case "flag":
      world.flag = step.value;
      break;
    case "standalone":
      world.standalone = step.value;
      break;
    case "texts":
      world.texts = clone(step.texts);
      break;
    case "existing":
      world.setExisting(step.present);
      break;
    case "stored":
      world.stored = step.raw;
      break;
    default:
      throw new Error(`unknown step ${step.op}`);
  }
}

// Play a scenario and give the lines after each step. A promise that the script made settles in
// the microtasks that follow the step, and it writes nothing.
async function play(scenario) {
  const spec = { ...clone(DEFAULTS), ...scenario.spec };
  const world = makeWorld(spec);
  const lines = [];
  for (const step of scenario.steps) {
    apply(world, step);
    await new Promise((resolve) => setImmediate(resolve));
    lines.push(world.lines);
    world.lines = [];
  }
  return lines;
}

const scenarios = [];
const add = (name, spec, ...steps) => scenarios.push({ name, spec, steps: [{ op: "load" }, ...steps] });
const adv = (ms) => ({ op: "advance", ms });
const click = { op: "click" };
const shown = [adv(1500), adv(16)];

// Which pages get the hint.
add("shows/iphone", {}, ...shown);
add("shows/ipad", { userAgent: IPAD, platform: "iPad" }, ...shown);
add("shows/ipad_desktop_mode", { userAgent: MAC, platform: "MacIntel", maxTouchPoints: 5 }, ...shown);
add("shows/ipod", { userAgent: IPHONE.replace("iPhone;", "iPod touch;") }, ...shown);
add("no/mac_safari", { userAgent: MAC, platform: "MacIntel", maxTouchPoints: 0 }, ...shown);
add("no/mac_with_one_touch_point", { userAgent: MAC, platform: "MacIntel", maxTouchPoints: 1 }, ...shown);
add("no/chrome_on_ios", { userAgent: CHROME_IOS }, ...shown);
add("no/webview_without_safari_token", { userAgent: WEBVIEW }, ...shown);
add("no/android", { userAgent: ANDROID, platform: "Linux armv8l", maxTouchPoints: 5 }, ...shown);
add("no/empty_agent", { userAgent: "", platform: "", maxTouchPoints: 0 }, ...shown);
add("shows/no_frames_uses_a_timer", { frames: false }, ...shown);

// Standing in the home screen.
add("no/navigator_standalone", { standalone: true }, ...shown);
add("shows/navigator_standalone_false", { standalone: false }, ...shown);
add("shows/navigator_standalone_truthy_text", { standalone: "yes" }, ...shown);
add("no/display_mode_standalone", { displayMode: "standalone" }, ...shown);
add("shows/display_mode_throws", { displayMode: "throws" }, ...shown);
add("shows/display_mode_absent", { displayMode: "absent" }, ...shown);

// The flag that the server's template sets, and what the old page stored.
add("no/flag_true", { flag: true }, ...shown);
add("shows/flag_false", { flag: false }, ...shown);
add("shows/flag_text_true", { flag: "true" }, ...shown);
add("shows/flag_one", { flag: 1 }, ...shown);
for (const [label, raw] of [
  ["dismissed", '{"dismissed":true,"dismissed_at":1700000000000,"schema_version":1}'],
  ["dismissed_only", '{"dismissed":true}'],
  ["not_dismissed", '{"dismissed":false}'],
  ["text_true", '{"dismissed":"true"}'],
  ["number_one", '{"dismissed":1}'],
  ["not_json", "x"],
  ["array", "[true]"],
  ["null_json", "null"],
  ["empty", ""],
  ["spaces", '  {"dismissed":true}  '],
  ["cut_short", '{"dismissed":true'],
  ["duplicate_key_last_wins", '{"dismissed":false,"dismissed":true}'],
]) {
  add(`stored/${label}`, { stored: raw }, ...shown);
}

// A browser that refuses storage.
for (const storage of ["blocked", "probe_fails", "probe_remove_fails", "read_fails", "write_fails"]) {
  add(`storage/${storage}_before`, { storage, stored: '{"dismissed":true}' }, ...shown);
  add(`storage/${storage}_then_dismiss`, { storage }, ...shown, click, adv(100));
}

// What the person sees.
add("texts/translated", { texts: TEXTS }, ...shown);
add("texts/chinese", { texts: CHINESE_TEXTS }, ...shown);
add("texts/no_i18n_uses_the_english_words", { texts: null }, ...shown);
add("texts/missing_keys_use_the_english_words", { texts: {} }, ...shown);
add("texts/key_echoed_uses_the_english_word", { texts: { [TITLE_KEY]: TITLE_KEY, [DESC_KEY]: DESC_KEY } }, ...shown);
add("texts/empty_text_uses_the_english_word", { texts: { [TITLE_KEY]: "", [DESC_KEY]: "", [LABEL_KEY]: "", [HINT_KEY]: "" } }, ...shown);
add("texts/only_the_title", { texts: { [TITLE_KEY]: "Only this" } }, ...shown);
for (const [index, text] of trickyStrings(5150, 8, 20).entries()) {
  add(`texts/tricky_${index}`, { texts: { [TITLE_KEY]: text, [DESC_KEY]: text + text, [LABEL_KEY]: text, [HINT_KEY]: text } }, ...shown);
}
add("texts/read_when_the_banner_is_built", { texts: TEXTS }, adv(1000), { op: "texts", texts: CHINESE_TEXTS }, adv(500), adv(16));
add("texts/changed_after_it_shows_stay", { texts: TEXTS }, ...shown, { op: "texts", texts: CHINESE_TEXTS }, adv(100));

// What changes while the page waits.
add("wait/shows_exactly_at_1500", {}, adv(1499), adv(1), adv(15), adv(1));
add("wait/dismissed_by_flag_during_the_wait", {}, adv(1000), { op: "flag", value: true }, adv(600), adv(100));
add("wait/dismissed_by_storage_during_the_wait", {}, adv(1000), { op: "stored", raw: '{"dismissed":true}' }, adv(600), adv(100));
add("wait/standalone_during_the_wait", {}, adv(1000), { op: "standalone", value: true }, adv(600), adv(100));
add("wait/standalone_then_not_during_the_wait", {}, adv(500), { op: "standalone", value: true }, adv(500), { op: "standalone", value: false }, adv(600), adv(100));
add("wait/another_banner_stands_there", {}, adv(1000), { op: "existing", present: true }, adv(600), adv(100));
add("wait/another_banner_is_there_from_the_start", { existing: true }, ...shown);
add("wait/another_banner_leaves_before_the_time", { existing: true }, adv(1000), { op: "existing", present: false }, adv(600), adv(100));
add("wait/long_after_it_shows_nothing_more_happens", {}, ...shown, adv(60000));

// A dismissal.
add("dismiss/after_it_shows", {}, ...shown, adv(1234), click, adv(2000));
add("dismiss/before_the_frame", {}, adv(1500), adv(5), click, adv(100));
add("dismiss/twice", {}, ...shown, click, adv(10), click, adv(10));
add("dismiss/without_a_banner", {}, adv(100), click, adv(2000));
add("dismiss/stored_for_the_next_visit", {}, ...shown, click, { op: "stored", raw: null }, adv(10));
add("dismiss/fetch_rejects", { fetch: "rejects" }, ...shown, click, adv(100));
add("dismiss/fetch_throws", { fetch: "throws" }, ...shown, click, adv(100));
add("dismiss/after_the_flag_was_set_by_hand", { flag: false }, ...shown, click, { op: "flag", value: false }, adv(10));
add("dismiss/time_in_the_record", {}, adv(1500), adv(16), adv(7777), click, adv(1));

// Random scenarios: a spec and a list of steps drawn from the same parts.
function randomScenario(seed) {
  const r = rng(0x1005a2a5 + seed);
  const agents = [
    ["shows", IPHONE, "iPhone", 5],
    ["shows", IPAD, "iPad", 5],
    ["shows", MAC, "MacIntel", 5],
    ["no", MAC, "MacIntel", 0],
    ["no", CHROME_IOS, "iPhone", 5],
    ["no", ANDROID, "Linux armv8l", 5],
    ["no", WEBVIEW, "iPhone", 5],
    ["no", "", "", 0],
  ];
  const [, userAgent, platform, maxTouchPoints] = r.pick(agents);
  const spec = {
    userAgent,
    platform,
    maxTouchPoints,
    standalone: r.pick([null, null, null, true, false, "yes"]),
    displayMode: r.pick(["browser", "browser", "browser", "standalone", "throws", "absent"]),
    flag: r.pick([null, null, null, true, false, "true", 1]),
    stored: r.pick([null, null, null, '{"dismissed":true}', '{"dismissed":false}', "x", "[]"]),
    storage: r.pick(["ok", "ok", "ok", "ok", "blocked", "probe_fails", "probe_remove_fails", "read_fails", "write_fails"]),
    texts: r.pick([null, {}, TEXTS, CHINESE_TEXTS, { [TITLE_KEY]: "Only" }]),
    frames: r.chance(0.7),
    fetch: r.pick(["ok", "ok", "rejects", "throws"]),
    existing: r.chance(0.1),
  };
  const steps = [{ op: "load" }];
  const count = r.int(2, 9);
  for (let i = 0; i < count; i += 1) {
    const kind = r.pick(["advance", "advance", "advance", "click", "flag", "standalone", "texts", "existing", "stored"]);
    if (kind === "advance") steps.push(adv(r.pick([0, 1, 5, 15, 16, 17, 100, 499, 500, 1000, 1499, 1500, 1501, 1700, 3000])));
    else if (kind === "click") steps.push(click);
    else if (kind === "flag") steps.push({ op: "flag", value: r.pick([null, true, false, "true", 1]) });
    else if (kind === "standalone") steps.push({ op: "standalone", value: r.pick([null, true, false, "yes"]) });
    else if (kind === "texts") steps.push({ op: "texts", texts: r.pick([{}, TEXTS, CHINESE_TEXTS]) });
    else if (kind === "existing") steps.push({ op: "existing", present: r.chance(0.5) });
    else steps.push({ op: "stored", raw: r.pick([null, '{"dismissed":true}', '{"dismissed":false}', "x"]) });
  }
  steps.push(adv(2000));
  return { name: `random/${String(seed).padStart(3, "0")}`, spec, steps };
}
for (let seed = 0; seed < 120; seed += 1) scenarios.push(randomScenario(seed));

const recorded = [];
for (const scenario of scenarios) {
  recorded.push({ ...scenario, lines: await play(scenario) });
}

writeVectors("ui_ios_banner", {
  source: "static/js/ios_a2hs_hint.js",
  defaults: DEFAULTS,
  scenarios: recorded,
});
