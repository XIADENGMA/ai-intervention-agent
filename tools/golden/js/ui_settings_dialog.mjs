// Records the small rules of the settings dialog: the four status rows, the icons, the key rules of
// the panel, the Tab trap and the template fill.
//
//     node tools/golden/js/ui_settings_dialog.mjs
//
// Writes contract/vectors/ui_settings_dialog.json. Replayed by
// crates/aiia-ui-core/tests/vectors_ui_settings_dialog.rs.
//
// The recorder runs the real `settings-manager.js` and `dom-security.js` in a Node `vm` context.
//
// Sections:
//
// * `icons`: `getStatusIcon` for each word it knows and for one it does not.
// * `status`: `updateStatus` for every combination of what the browser can say.
// * `keys`: the keydown handler of the panel, for composing and plain keys.
// * `trap`: `DOMSecurity.trapTabFocus` over lists of controls, the focused control and the key.
// * `trap_selector`: the selector that the trap passes to `querySelectorAll`.
// * `replace`: `String.prototype.replace` with a text pattern and the `$` patterns.

import fs from "node:fs";
import path from "node:path";
import vm from "node:vm";
import { PAGE_JS, writeVectors } from "./_ui.mjs";

const read = (name) => fs.readFileSync(path.join(PAGE_JS, name), "utf8");

// The `t` of the recorder: `key{name=value,...}` with the names in order.
const say = (key, params) =>
  key +
  (params !== null && typeof params === "object"
    ? `{${Object.keys(params)
        .sort()
        .map((name) => `${name}=${String(params[name])}`)
        .join(",")}}`
    : "");

function makeContext(extra = {}) {
  const log = [];
  const sandbox = {
    console: { debug() {}, log() {}, warn() {}, error() {} },
    t: say,
    document: {
      getElementById: () => null,
      querySelector: () => null,
      addEventListener: (type, handler) => log.push({ type, handler }),
    },
    notificationManager: { isSupported: true, permission: "default", audioContext: null },
    module: { exports: {} },
    ...extra,
  };
  sandbox.window = sandbox;
  sandbox.globalThis = sandbox;
  const context = vm.createContext(sandbox);
  vm.runInContext(read("settings-manager.js"), context, { filename: "settings-manager.js" });
  return { sandbox, log, exports: sandbox.module.exports };
}

const data = { recorded_by: "tools/golden/js/ui_settings_dialog.mjs", node: process.version };

// --- icons

{
  const { exports: page } = makeContext();
  const manager = new page.SettingsManager();
  data.icons = ["success", "error", "warning", "paused", "other", ""].map((word) => ({
    word,
    html: manager.getStatusIcon(word),
  }));
}

// --- status rows

{
  const written = new Map();
  const elements = new Map();
  const element = (id) => {
    if (!elements.has(id)) {
      elements.set(id, {
        set innerHTML(html) {
          written.set(id, html);
        },
      });
    }
    return elements.get(id);
  };
  const { sandbox, exports: page } = makeContext({
    document: { getElementById: element, querySelector: () => null, addEventListener() {} },
  });
  const manager = new page.SettingsManager();
  const cases = [];
  // A row is an icon and a text. The icon is one of the four strings of `icons`, so the case keeps
  // the word of the icon and the text, and the replay puts them together again.
  const words = ["success", "error", "warning", "paused"];
  const split = (html) => {
    const word = words.find((candidate) => html.startsWith(manager.getStatusIcon(candidate)));
    if (word === undefined) throw new Error(`a row starts with no known icon: ${html}`);
    return { icon: word, text: html.slice(manager.getStatusIcon(word).length) };
  };
  const audios = [null, "running", "suspended", "closed", "interrupted", "", "odd <b>state</b>"];
  const origins = ["", "https://a.example:8080", "http://192.168.1.2:8080", "<b>x</b>"];
  for (const supported of [true, false]) {
    for (const secure of [true, false, null]) {
      for (const permission of ["granted", "denied", "default", "other"]) {
        for (const audio of audios) {
          for (const origin of origins) {
            written.clear();
            sandbox.notificationManager = {
              isSupported: supported,
              permission,
              audioContext: audio === null ? null : { state: audio },
            };
            if (secure === null) delete sandbox.isSecureContext;
            else sandbox.isSecureContext = secure;
            sandbox.location = { origin };
            manager.updateStatus();
            cases.push({
              supported,
              permission,
              audio,
              secure,
              origin,
              rows: {
                browser: split(written.get("browser-support-status")),
                permission: split(written.get("notification-permission-status")),
                audio: split(written.get("audio-status")),
                secure: split(written.get("notification-secure-context-status")),
              },
            });
          }
        }
      }
    }
  }
  data.status = cases;
}

// --- the keydown handler of the panel

{
  const cases = [];
  const events = [];
  for (const isComposing of [true, false, undefined]) {
    for (const keyCode of [229, 27, 9, 0, undefined]) {
      for (const key of ["Escape", "Tab", "Enter", "Process"]) {
        events.push({ isComposing, keyCode, key });
      }
    }
  }
  for (const event of events) {
    const calls = [];
    const { sandbox, log, exports: page } = makeContext();
    sandbox.DOMSecurity = { trapTabFocus: () => calls.push("trap") };
    const manager = new page.SettingsManager();
    manager.hideSettings = () => calls.push("hide");
    manager._attachSettingsKeydownHandler({ id: "panel" });
    const handler = log.find((entry) => entry.type === "keydown").handler;
    handler({ ...event });
    cases.push({
      is_composing: event.isComposing === undefined ? null : event.isComposing,
      key_code: event.keyCode === undefined ? null : event.keyCode,
      key: event.key,
      calls,
    });
  }
  data.keys = cases;
}

// --- the Tab trap

{
  const context = vm.createContext({ console });
  context.window = context;
  context.document = { activeElement: null };
  vm.runInContext(read("dom-security.js"), context, { filename: "dom-security.js" });
  const Trap = context.DOMSecurity;

  let selector = null;
  const run = (controls, active, shift, key) => {
    const events = [];
    const focused = [];
    const nodes = controls.map((control, place) => ({
      offsetParent: control.rendered ? {} : null,
      hasAttribute: (name) => name === "aria-hidden" && control.aria_hidden,
      focus: () => focused.push(place),
    }));
    context.document.activeElement = active === null ? { other: true } : nodes[active];
    const panel = {
      querySelectorAll(value) {
        selector = value;
        return nodes;
      },
    };
    const event = {
      key,
      shiftKey: shift,
      preventDefault: () => events.push("prevent"),
    };
    Trap.trapTabFocus(panel, event);
    return { prevented: events.length > 0, focused: focused.length === 0 ? null : focused[0] };
  };

  const flags = [
    { rendered: true, aria_hidden: false },
    { rendered: true, aria_hidden: true },
    { rendered: false, aria_hidden: false },
    { rendered: false, aria_hidden: true },
  ];
  const lists = [[]];
  for (let size = 1; size <= 4; size += 1) {
    let next = [[]];
    for (let place = 0; place < size; place += 1) {
      next = next.flatMap((head) => flags.map((flag) => [...head, flag]));
    }
    lists.push(...next);
  }
  const cases = [];
  for (const controls of lists) {
    const actives = [null, ...controls.map((_, place) => place)];
    for (const active of actives) {
      for (const shift of [false, true]) {
        cases.push({ controls, active, shift, key: "Tab", ...run(controls, active, shift, "Tab") });
      }
    }
  }
  // Another key does nothing, whatever the list says.
  for (const key of ["Enter", "Escape", "tab", "Shift"]) {
    const controls = [flags[0], flags[0]];
    cases.push({ controls, active: 1, shift: false, key, ...run(controls, 1, false, key) });
  }
  data.trap = cases;
  data.trap_selector = selector;
}

// --- String.prototype.replace with a text pattern

{
  const texts = ["", "x", "a {x} b {x}", "Opened with {editor}.", "no match", "{x}{x}", "a{x}b"];
  const patterns = ["{x}", "{editor}", "", "b", "{url}"];
  const replacements = ["", "1", "$", "$$", "$&", "[$&]", "$`", "$'", "$1", "$<a>", "a$", "$$$&", "😀", "vs code"];
  const cases = [];
  for (const text of texts) {
    for (const pattern of patterns) {
      for (const replacement of replacements) {
        cases.push({ text, pattern, replacement, result: text.replace(pattern, replacement) });
      }
    }
  }
  data.replace = cases;
}

writeVectors("ui_settings_dialog", data);
