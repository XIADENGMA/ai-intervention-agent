// Records the tile of one picture: `DOMSecurity.createImagePreview` of `dom-security.js`.
//
//     node tools/golden/js/ui_images_tile.mjs
//
// Writes contract/vectors/ui_images_tile.json(.gz). Replayed by
// crates/aiia-ui-core/tests/vectors_ui_images_tile.rs.
//
// The recorder runs the real `dom-security.js` in a Node `vm` context with a recording DOM: an
// element keeps its tag, its id, its class, its text, its attributes, its `src` and `alt`, and its
// children. The page writes numbers and `undefined` into `src` and `alt`, and a browser turns
// them into text, so the stand-in does the same. Each handler that a tile carries is run once, and
// the dump says what it called. `t` writes `key{name=value,...}` and `formatNumber` writes
// `n(value;digits)`, so a replay can tell which digits the tile asked for.
//
// A case holds the item, whether it is loading, and the dump of the tile.

import { enc, rng, writeVectors } from "./_ui.mjs";
import { DOM_SECURITY, loadScripts, say } from "./_images.mjs";

class FakeElement {
  constructor(tag) {
    this.tag = tag;
    this.id = "";
    this.className = "";
    this.attrs = {};
    this.children = [];
    this.listeners = [];
    this.onclick = null;
    this.textSet = undefined;
    this.srcSet = undefined;
    this.altSet = undefined;
  }

  set textContent(value) {
    this.textSet = value === null ? "" : String(value);
  }

  set src(value) {
    this.srcSet = String(value);
  }

  set alt(value) {
    this.altSet = String(value);
  }

  appendChild(child) {
    this.children.push(child);
    return child;
  }

  setAttribute(name, value) {
    this.attrs[name] = String(value);
  }

  addEventListener(type, handler) {
    this.listeners.push({ type, handler });
  }
}

function makeWorld(calls) {
  const sandbox = {
    console: { debug() {}, log() {}, warn() {}, error() {} },
    document: { createElement: (tag) => new FakeElement(tag) },
    AIIA_I18N: {
      t: say,
      formatNumber: (value, options) => `n(${value};${options.maximumFractionDigits})`,
    },
    openImageModal: (...args) => calls.push(["openImageModal", ...args]),
    // The id of a picture is a number in the page and a text in the port, so the call says the text.
    removeImage: (id) => calls.push(["removeImage", String(id)]),
  };
  loadScripts(sandbox, [DOM_SECURITY]);
  return sandbox;
}

// The tile as a tree. An element with a handler says what the handler called when it ran.
function dump(element, calls) {
  const out = { tag: element.tag };
  if (element.id !== "") out.id = element.id;
  if (element.className !== "") out.class = element.className;
  if (element.textSet !== undefined) out.text = element.textSet;
  if (element.srcSet !== undefined) out.src = element.srcSet;
  if (element.altSet !== undefined) out.alt = element.altSet;
  if (Object.keys(element.attrs).length > 0) out.attrs = element.attrs;
  const handlers = [...element.listeners.map((entry) => entry.handler), ...(element.onclick ? [element.onclick] : [])];
  if (handlers.length > 0) {
    out.click = handlers.map((handler) => {
      calls.length = 0;
      handler();
      return calls.map((call) => [...call]);
    });
  }
  if (element.children.length > 0) out.children = element.children.map((child) => dump(child, calls));
  return out;
}

const cases = [];
function record(name, item, loading) {
  const calls = [];
  const world = makeWorld(calls);
  const tile = world.DOMSecurity.createImagePreview({ ...item }, loading);
  cases.push({ name, item: enc(item), loading, tile: enc(dump(tile, calls)) });
}

const base = { id: 1700000000000.5, name: "photo.png", size: 2048, previewUrl: "blob:http://127.0.0.1:8080/aa", base64: undefined };

record("a picture that is ready", base, false);
record("a picture that is loading", base, true);
record("a loading picture without a preview", { ...base, previewUrl: undefined }, true);
record("a picture without a preview URL", { ...base, previewUrl: undefined }, false);
record("a picture with an empty preview URL", { ...base, previewUrl: "", base64: "data:image/png;base64,AAAA" }, false);
record("a picture with a data URI and no preview URL", { ...base, previewUrl: undefined, base64: "data:image/png;base64,AAAA" }, false);
record("a picture with an empty name", { ...base, name: "" }, false);
record("a picture with markup in its name", { ...base, name: '<b onclick="x()">"a"&.png' }, false);
record("a picture of size zero", { ...base, size: 0 }, false);
record("a picture of negative zero size", { ...base, size: -0 }, false);
record("a picture of a fractional size", { ...base, size: 12345.678 }, false);
record("a picture that is not a number in size", { ...base, size: NaN }, false);
record("a picture of a huge size", { ...base, size: 10 * 1024 * 1024 }, false);
record("an id with spaces and quotes", { ...base, id: 'a "b" c' }, false);
record("an id that is a number", { ...base, id: 17 }, false);
record("a loading tile of that id", { ...base, id: 'a "b" c' }, true);

const r = rng(20260303);
const NAMES = ["", "a.png", "photo (1).jpg", "名前.png", "<script>.png", " lead.png", "x".repeat(300), "a\nb.png", "q\"'.gif"];
const SIZES = [0, 1, 100, 1023, 1024, 1025, 1536, 2048.5, 99999, 1e6, 10485760, 123456789.123, NaN, -5, 0.4];
const URLS = [undefined, "", "blob:http://127.0.0.1:8080/00000000-0000-0000-0000-000000000001", "data:image/png;base64,QUJD", "http://x/y.png"];
for (let index = 0; index < 160; index += 1) {
  const item = { id: 1700000000000 + index + r.int(0, 999) / 1000, name: r.pick(NAMES), size: r.pick(SIZES), previewUrl: r.pick(URLS), base64: r.pick(URLS) };
  record(`random ${index}`, item, r.chance(0.3));
}

writeVectors("ui_images_tile", { recorded_by: "tools/golden/js/ui_images_tile.mjs", cases });
