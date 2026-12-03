// Records the large view of a picture: `openImageModal`, `closeImageModal`, `handleModalKeydown`,
// `closeImageModalFromPrompt` and the click handlers of `image-upload.js`.
//
//     node tools/golden/js/ui_images_modal.mjs
//
// Writes contract/vectors/ui_images_modal.json(.gz). Replayed by
// crates/aiia-ui-core/tests/vectors_ui_images_modal.rs.
//
// The recorder runs the real script in a Node `vm` context against a small recording page: the
// modal, its image, its caption and its close button, a document that knows which element has the
// focus and which elements are still in it, and the keydown listeners that the page adds and
// removes. Every write that the page makes to an element goes into a log in the order it happens.
// After each step the recorder reads the module state of the script (the serial, the source, the
// flag of the keydown listeners, the element that gets the focus back) and the state of the
// elements.
//
// A script is a list of steps. A step names an operation and gives its effects, what it returned,
// and the state after it. Scripts are of two kinds: ones written by hand for the cases that
// matter, and ones that a seeded generator makes, so that the sequences that nobody thought of
// are recorded too.

import { enc, rng, writeVectors } from "./_ui.mjs";
import { loadScripts, say, UPLOAD, VALIDATION } from "./_images.mjs";

class FakeElement {
  constructor(name, page) {
    this.name = name;
    this.page = page;
    this.classes = new Set();
    this.attrs = new Map();
    this.listeners = [];
    this.dataset = {};
    this.complete = false;
    this.naturalWidth = 0;
    this.naturalHeight = 0;
    this.attached = true;
    this.classList = {
      add: (name) => {
        page.log.push(["classAdd", this.name, name]);
        this.classes.add(name);
      },
      remove: (name) => {
        page.log.push(["classRemove", this.name, name]);
        this.classes.delete(name);
      },
      contains: (name) => this.classes.has(name),
    };
  }

  set src(value) {
    this.page.log.push(["set", this.name, "src", String(value)]);
    this.srcValue = String(value);
    this.attrs.set("src", String(value));
  }

  get src() {
    return this.srcValue;
  }

  set alt(value) {
    this.page.log.push(["set", this.name, "alt", String(value)]);
    this.altValue = String(value);
  }

  set textContent(value) {
    this.page.log.push(["set", this.name, "text", String(value)]);
    this.textValue = String(value);
  }

  setAttribute(name, value) {
    this.page.log.push(["setAttr", this.name, name, String(value)]);
    this.attrs.set(name, String(value));
  }

  removeAttribute(name) {
    this.page.log.push(["removeAttr", this.name, name]);
    this.attrs.delete(name);
  }

  focus() {
    this.page.log.push(["focus", this.name]);
    this.page.document.activeElement = this;
  }

  querySelector(selector) {
    return selector === ".image-modal-close" ? this.page.closeButton : null;
  }

  addEventListener(type, handler, options) {
    this.listeners.push({ type, handler, once: !!(options && options.once) });
    if (this.name === "image" && type === "load") this.page.log.push(["listen", "image", "load"]);
  }

  // A click on the element, or the load of the image: runs the listeners in order.
  fire(type, event) {
    const now = this.listeners.filter((entry) => entry.type === type);
    for (const entry of now) {
      if (entry.once) this.listeners.splice(this.listeners.indexOf(entry), 1);
      entry.handler({ ...event, target: event.target ?? this });
    }
  }
}

function makePage() {
  const page = { log: [], keyListeners: [], present: { modal: true, image: true, info: true } };
  page.modal = new FakeElement("modal", page);
  page.image = new FakeElement("image", page);
  page.info = new FakeElement("info", page);
  page.closeButton = new FakeElement("close", page);
  page.opener = new FakeElement("opener", page);
  page.other = new FakeElement("other", page);
  const byId = { "image-modal": "modal", "modal-image": "image", "modal-info": "info" };
  page.document = {
    activeElement: page.opener,
    readyState: "complete",
    getElementById: (id) => {
      const name = byId[id];
      return name && page.present[name] ? page[name] : null;
    },
    querySelector: (selector) => (selector === ".image-modal-close" ? page.closeButton : null),
    contains: (element) => element.attached,
    addEventListener: (type, handler) => {
      if (type !== "keydown") return;
      page.log.push(["listen", "document", type, handler.name]);
      page.keyListeners.push(handler);
    },
    removeEventListener: (type, handler) => {
      if (type !== "keydown") return;
      page.log.push(["unlisten", "document", type, handler.name]);
      const at = page.keyListeners.indexOf(handler);
      if (at >= 0) page.keyListeners.splice(at, 1);
    },
  };
  return page;
}

function makeWorld() {
  const page = makePage();
  const sandbox = {
    console: { debug() {}, log() {}, warn() {}, error() {} },
    performance: { now: () => 0 },
    Date: { now: () => 1_700_000_000_000 },
    t: say,
    showStatus: () => {},
    AIIA_I18N: {
      t: say,
      formatNumber: (value, options) => `n(${value};${options.maximumFractionDigits})`,
    },
    module: { exports: {} },
    taskImages: {},
    requestAnimationFrame: () => 0,
    setTimeout: () => 0,
    clearTimeout: () => {},
    setInterval: () => 0,
    clearInterval: () => {},
    document: page.document,
    addEventListener: () => {},
  };
  const { run } = loadScripts(sandbox, [VALIDATION, UPLOAD]);
  // The script ran its own start when the page had no modal. It runs again, as it does when the
  // page is ready, and a second run must add nothing.
  run("_initImageModalOnce()");
  run("_initImageModalOnce()");
  page.log.length = 0;
  return { page, sandbox, run };
}

const nameOf = (element) => (element ? element.name : null);

function state(world) {
  const { page, run } = world;
  return {
    shown: page.modal.classes.has("show"),
    hidden: page.modal.attrs.has("hidden") ? page.modal.attrs.get("hidden") : null,
    src: page.image.attrs.has("src") ? page.image.attrs.get("src") : null,
    alt: page.image.altValue ?? null,
    info: page.info.textValue ?? null,
    active: nameOf(page.document.activeElement),
    serial: run("_imageModalOpenSerial"),
    source: run("_imageModalSource"),
    attached: run("_imageModalKeydownHandlersAttached"),
    keyListeners: page.keyListeners.map((handler) => handler.name),
    previous: nameOf(run("_imageModalPreviouslyFocusedElement")),
    loadListeners: page.image.listeners.length,
  };
}

// One step of a script. `ret` is what the function gave back, when it gives one.
function perform(world, op) {
  const { page, sandbox, run } = world;
  switch (op.op) {
    case "open": {
      // The image of the stand-in has the pixels that the script says it has when `src` is set.
      const natural = op.natural ?? { complete: false, width: 0, height: 0 };
      page.image.complete = natural.complete;
      page.image.naturalWidth = natural.width;
      page.image.naturalHeight = natural.height;
      const size = op.size === undefined ? undefined : op.size;
      const options = op.source ? { source: op.source } : op.options;
      return sandbox.openImageModal(op.src, op.name, size, options);
    }
    case "close":
      return sandbox.closeImageModal();
    case "from_prompt":
      return sandbox.closeImageModalFromPrompt();
    case "key": {
      const event = { key: op.key, preventDefault: () => page.log.push(["preventDefault"]) };
      for (const handler of [...page.keyListeners]) handler(event);
      return undefined;
    }
    case "click": {
      const target = op.target === "modal" ? page.modal : op.target === "close" ? page.closeButton : page.other;
      const holder = op.target === "close" ? page.closeButton : page.modal;
      holder.fire("click", { target });
      return undefined;
    }
    case "load": {
      page.image.complete = op.natural.complete;
      page.image.naturalWidth = op.natural.width;
      page.image.naturalHeight = op.natural.height;
      page.image.fire("load", {});
      return undefined;
    }
    case "focus":
      page.document.activeElement = page[op.target];
      return undefined;
    case "detach":
      page[op.target].attached = false;
      return undefined;
    case "attach":
      page[op.target].attached = true;
      return undefined;
    case "remove_part":
      page.present[op.part] = false;
      return undefined;
    case "restore_part":
      page.present[op.part] = true;
      return undefined;
    default:
      throw new Error(`unknown op ${op.op}`);
  }
}

// What the page needs to hear to hook up the close button and the background: the listeners that
// `_initImageModalOnce` added, which the replay checks as the first step of every script.
function wiring(world) {
  const { page } = world;
  return {
    modal: page.modal.listeners.map((entry) => `${entry.type}:${entry.handler.name}`),
    close: page.closeButton.listeners.map((entry) => `${entry.type}:${entry.handler.name}`),
    inited: page.modal.dataset.aiiaInited ?? null,
  };
}

const scripts = [];
function script(name, ops) {
  const world = makeWorld();
  const steps = [];
  for (const op of ops) {
    world.page.log.length = 0;
    const ret = perform(world, op);
    steps.push({ op, ret: ret === undefined ? null : ret, effects: [...world.page.log], after: state(world) });
  }
  scripts.push({ name, wiring: wiring(world), steps });
}

const LOADED = { complete: true, width: 1280, height: 720 };
const STALE = { complete: false, width: 640, height: 480 };
const ZERO = { complete: true, width: 0, height: 0 };
const open = (extra = {}) => ({ op: "open", src: "blob:a", name: "a.png", size: 2048, ...extra });
const prompt = (extra = {}) => ({ op: "open", src: "/api/image/1", name: "figure", source: "prompt", ...extra });

script("an attached picture opens with its size", [open(), { op: "close" }]);
script("a picture of the message opens with its name", [prompt(), { op: "close" }]);
script("a picture of the message that is loaded shows its pixels at once", [prompt({ natural: LOADED }), { op: "close" }]);
script("a picture that loads later shows its pixels", [
  prompt(),
  { op: "load", natural: LOADED },
  { op: "close" },
]);
script("a picture that never loads keeps its name", [prompt({ natural: STALE }), { op: "close" }]);
script("a stale picture is not read until it is complete", [
  prompt({ natural: STALE }),
  { op: "load", natural: { complete: true, width: 300, height: 200 } },
]);
script("a picture without pixels keeps its name", [prompt({ natural: ZERO }), { op: "load", natural: ZERO }]);
script("a picture of fractional pixels is rounded", [
  prompt(),
  { op: "load", natural: { complete: true, width: 99.5, height: 100.4 } },
]);
script("a late load of a closed view writes nothing", [prompt(), { op: "close" }, { op: "load", natural: LOADED }]);
script("a late load of the first picture does not write over the second", [
  prompt({ name: "first" }),
  prompt({ name: "second", src: "/api/image/2" }),
  { op: "load", natural: LOADED },
]);
script("a late load of a picture that was replaced by an attached one", [
  prompt({ name: "first" }),
  open(),
  { op: "load", natural: LOADED },
]);
script("a nameless picture of the message", [prompt({ name: "" }), { op: "load", natural: LOADED }]);
script("a nameless attached picture", [open({ name: "" })]);
script("a size of zero", [open({ size: 0 })]);
script("a size that is not finite", [open({ size: NaN }), open({ size: Infinity }), open({ size: -Infinity })]);
script("a negative size", [open({ size: -1024 })]);
script("a fractional size", [open({ size: 1234.5678 })]);
script("a size that is a text", [open({ size: "2048" })]);
script("opening twice keeps the first focus and one set of listeners", [
  open(),
  { op: "focus", target: "other" },
  open({ src: "blob:b" }),
  { op: "close" },
]);
script("closing gives the focus back to the opener", [
  { op: "focus", target: "other" },
  open(),
  { op: "close" },
]);
script("closing does not focus an opener that left the page", [
  open(),
  { op: "detach", target: "opener" },
  { op: "close" },
]);
script("closing twice", [open(), { op: "close" }, { op: "close" }]);
script("closing without opening", [{ op: "close" }]);
script("closing when the modal is gone", [open(), { op: "remove_part", part: "modal" }, { op: "close" }]);
script("opening when the modal is gone", [{ op: "remove_part", part: "modal" }, open(), { op: "restore_part", part: "modal" }]);
script("opening when the image is gone", [{ op: "remove_part", part: "image" }, open()]);
script("opening when the caption is gone", [{ op: "remove_part", part: "info" }, open()]);
script("closing when the image is gone", [open(), { op: "remove_part", part: "image" }, { op: "close" }]);
script("a refused opening does not count", [
  { op: "remove_part", part: "info" },
  open(),
  { op: "restore_part", part: "info" },
  open(),
]);
script("escape closes", [open(), { op: "key", key: "Escape" }]);
script("other keys do nothing", [open(), { op: "key", key: "Enter" }, { op: "key", key: "a" }, { op: "key", key: "esc" }]);
script("tab goes to the close button", [open(), { op: "focus", target: "other" }, { op: "key", key: "Tab" }]);
script("shift tab goes to the close button too", [open(), { op: "key", key: "Tab", shift: true }]);
script("keys after closing do nothing", [open(), { op: "close" }, { op: "key", key: "Escape" }, { op: "key", key: "Tab" }]);
script("keys after two openings and one closing", [open(), open(), { op: "close" }, { op: "key", key: "Escape" }]);
script("a click on the background closes", [open(), { op: "click", target: "modal" }]);
script("a click on the picture does not", [open(), { op: "click", target: "other" }]);
script("a click on the close button closes", [open(), { op: "click", target: "close" }]);
script("a click on the background of a closed view", [{ op: "click", target: "modal" }]);
script("the message closes its own picture", [prompt(), { op: "from_prompt" }]);
script("the message does not close an attached picture", [open(), { op: "from_prompt" }, { op: "close" }]);
script("an attached picture after one of the message resets the source", [prompt(), open(), { op: "from_prompt" }]);
script("the message closes only once", [prompt(), { op: "from_prompt" }, { op: "from_prompt" }]);
script("an option that is no prompt is no prompt", [open({ options: { source: "other" } }), { op: "from_prompt" }]);
script("an option of another kind", [open({ options: { source: 1 } }), { op: "from_prompt" }]);
script("nothing to close for the message", [{ op: "from_prompt" }]);
script("the opener is a text box and gets the focus back", [
  { op: "focus", target: "other" },
  prompt(),
  { op: "key", key: "Escape" },
]);

// Random scripts from a seed.
const r = rng(20260304);
const NATURALS = [LOADED, STALE, ZERO, { complete: false, width: 0, height: 0 }, { complete: true, width: 10, height: 20 }];
const SIZES = [undefined, 0, 1, 2048, 12345.5, NaN, Infinity, -5, "x"];
const NAMES = ["", "a.png", "figure", "名前.png", "<b>x</b>"];
const KEYS = ["Escape", "Tab", "Enter", "a", "ArrowLeft"];
function chooseOp(opened) {
  const roll = r.int(0, 99);
  if (roll < 25) {
    const size = r.pick(SIZES);
    const base = { op: "open", src: `blob:${r.int(0, 9)}`, name: r.pick(NAMES), natural: r.pick(NATURALS) };
    if (size !== undefined) base.size = size;
    if (r.chance(0.4)) base.source = "prompt";
    return base;
  }
  if (roll < 40) return { op: "close" };
  if (roll < 55) return { op: "key", key: r.pick(KEYS) };
  if (roll < 65) return { op: "click", target: r.pick(["modal", "other", "close"]) };
  if (roll < 77) return { op: "load", natural: r.pick(NATURALS) };
  if (roll < 83) return { op: "focus", target: r.pick(["opener", "other", "closeButton"]) };
  if (roll < 87) return { op: r.chance(0.5) ? "detach" : "attach", target: r.pick(["opener", "other"]) };
  if (roll < 93) return { op: "from_prompt" };
  return r.chance(0.5)
    ? { op: "remove_part", part: r.pick(["modal", "image", "info"]) }
    : { op: "restore_part", part: r.pick(["modal", "image", "info"]) };
}
for (let seed = 0; seed < 60; seed += 1) {
  const ops = [];
  for (let index = 0; index < 30; index += 1) ops.push(chooseOp(ops));
  script(`random ${seed}`, ops);
}

writeVectors("ui_images_modal", { recorded_by: "tools/golden/js/ui_images_modal.mjs", scripts: enc(scripts) });
