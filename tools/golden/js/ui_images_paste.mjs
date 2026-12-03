// Records the paste of pictures: `initializePasteFunction` of `image-upload.js`, from the clipboard
// to the files that it hands to `addImageToList`.
//
//     node tools/golden/js/ui_images_paste.mjs
//
// Writes contract/vectors/ui_images_paste.json(.gz). Replayed by
// crates/aiia-ui-core/tests/vectors_ui_images_paste.rs.
//
// The recorder runs the real script in a Node `vm` context. The page is a stand-in: the answer box
// has the focus, the clipboard is a scripted object, `File` keeps its bytes, and `atob` is the one
// of Node, which follows the same rules as the browsers (forgiving base64). `addImageToList`
// answers from a list, so that the count of added pictures can be anything.
//
// A case holds the clipboard, the time, the answers of `addImageToList` and the effects in order:
// whether the paste was cancelled, each file that went to `addImageToList`, the refresh of the
// strip and the line of the status bar. A file from the clipboard is named by its tag. A file that
// the page made from a data URI is described by its name, type, size, time and a checksum of its
// bytes, because the replay cannot see the object.
//
// A second section holds `atob` on its own, since the paste hangs on its rules.

import { enc, rng, writeVectors } from "./_ui.mjs";
import { loadScripts, say, settle, stamp, UPLOAD, VALIDATION } from "./_images.mjs";

const LIMIT_UNITS = 15 * 1024 * 1024;

// FNV-1a over the bytes, as 16 hex digits: a checksum that the replay can compute again.
function fnv1a(bytes) {
  let hash = 0xcbf29ce484222325n;
  for (const byte of bytes) {
    hash ^= BigInt(byte);
    hash = (hash * 0x100000001b3n) & 0xffffffffffffffffn;
  }
  return hash.toString(16).padStart(16, "0");
}

// A text that the case holds in pieces, so that the file stays small: a text, or a list of texts
// and of `{"$repeat": [unit, n]}`.
const expand = (value) => {
  if (Array.isArray(value)) return value.map(expand).join("");
  if (value !== null && typeof value === "object" && "$repeat" in value) {
    return value.$repeat[0].repeat(value.$repeat[1]);
  }
  return value;
};

class FakeFile {
  constructor(parts, name, options) {
    this.bytes = parts[0];
    this.name = name;
    this.type = options.type;
    this.lastModified = options.lastModified;
    this.size = parts[0].length;
  }
}

const describeFile = (file) =>
  file instanceof FakeFile
    ? {
        generated: true,
        name: file.name,
        type: file.type,
        size: file.size,
        lastModified: file.lastModified,
        sum: fnv1a(file.bytes),
      }
    : { generated: false, tag: file.tag };

// The clipboard of a case: the items, the files and the two texts that `getData` gives.
function makeClipboard(clip) {
  const fileOf = (def) => (def === null ? null : { ...def });
  const items = clip.items.map((item) =>
    item === null
      ? null
      : { kind: item.kind, type: item.type, getAsFile: () => fileOf(item.file) },
  );
  const files = clip.files.map(fileOf);
  const data = { "text/html": expand(clip.html), "text/plain": expand(clip.plain) };
  // A collection without an iterator: the page then reads it by index and `length`.
  const asList = (list) => {
    const out = { length: list.length };
    list.forEach((entry, index) => {
      out[index] = entry;
    });
    return out;
  };
  return {
    items: clip.listOnly ? asList(items) : items,
    files: clip.listOnly ? asList(files) : files,
    // The browsers answer "text" as "text/plain".
    getData: (type) => (type === "text" ? data["text/plain"] : (data[type] ?? "")),
  };
}

async function paste(clip, now, answers) {
  const log = [];
  const textarea = { tag: "textarea" };
  const doc = {
    activeElement: textarea,
    hidden: false,
    readyState: "complete",
    handlers: {},
    addEventListener: (type, handler) => {
      doc.handlers[type] = handler;
    },
    removeEventListener: () => {},
    getElementById: (id) => (id === "feedback-text" ? textarea : null),
  };
  const sandbox = {
    console: { debug() {}, log() {}, warn() {}, error() {} },
    performance: { now: () => 0 },
    Date: { now: () => now },
    t: say,
    showStatus: (message, level) => log.push(["status", message, level]),
    AIIA_I18N: { t: say },
    module: { exports: {} },
    taskImages: {},
    requestAnimationFrame: (callback) => {
      Promise.resolve().then(callback);
    },
    setTimeout: () => 0,
    clearTimeout: () => {},
    setInterval: () => 0,
    clearInterval: () => {},
    document: doc,
    addEventListener: () => {},
    File: FakeFile,
    atob: globalThis.atob,
  };
  const { run } = loadScripts(sandbox, [VALIDATION, UPLOAD]);
  const queue = [...answers];
  sandbox.addImageToList = async (file) => {
    const ok = queue.length > 0 ? queue.shift() : true;
    log.push(["add", describeFile(file), ok]);
    return ok;
  };
  sandbox.updateImagePreviewVisibility = () => log.push(["visibility"]);
  run("initializePasteFunction()");
  const event = { clipboardData: makeClipboard(clip), preventDefault: () => log.push(["preventDefault"]) };
  await doc.handlers.paste(event);
  await settle();
  return log;
}

const file = (tag, type = "image/png", extra = {}) => ({
  tag,
  name: `${tag}.png`,
  type,
  size: 1000,
  lastModified: stamp,
  ...extra,
});
const item = (def, kind = "file", type = def.type) => ({ kind, type, file: def });
const text = (type) => ({ kind: "string", type, file: null });
const clipOf = (parts = {}) => ({ items: [], files: [], html: "", plain: "", listOnly: false, ...parts });

// Tiny payloads. The paste decodes them and never looks at the picture.
const PNG = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNkYPhfDwAChwGA60e6kgAAAABJRU5ErkJggg==";
const JPEG = "/9j/4AAQSkZJRgABAQEASABIAAD/2wBDAP//////////////////////////////////////////////////////////////////////////////////////";
const uri = (mime, payload) => `data:${mime};base64,${payload}`;

const cases = [];
const record = async (name, clip, answers = [], now = stamp) => {
  const effects = await paste(clip, now, answers);
  cases.push({ name, clip: enc(clip), now, answers, effects: enc(effects) });
};

// Files in the clipboard.
await record("one image file", clipOf({ items: [item(file("a"))] }));
await record("two image files", clipOf({ items: [item(file("a")), item(file("b", "image/jpeg"))] }), [true, false]);
await record("a file with text beside it", clipOf({ items: [item(file("a")), text("text/plain")], plain: "hello" }));
await record("an image file and a data URI as text", clipOf({ items: [item(file("a"))], plain: uri("image/png", PNG) }));
await record("an item that is not a file", clipOf({ items: [item(file("a"), "string", "image/png")] }));
await record("a file that is no image", clipOf({ items: [item(file("a", "application/pdf"))] }));
await record("an image item without a file", clipOf({ items: [item(null, "file", "image/png")] }));
await record("an image item without a type", clipOf({ items: [{ kind: "file", type: "", file: file("a") }] }));
await record("a null item then a file", clipOf({ items: [null, item(file("a"))] }));
await record("the file list when the items hold none", clipOf({ files: [file("a"), file("b", "text/plain"), null] }));
await record("the file list is read by index", clipOf({ files: [file("a"), file("b", "image/gif")], listOnly: true }));
await record("the items are read by index", clipOf({ items: [item(file("a")), item(file("b"))], listOnly: true }));
await record("items win over the file list", clipOf({ items: [item(file("a"))], files: [file("b")] }));
await record("nothing in the clipboard", clipOf());
await record("only text", clipOf({ plain: "just words", html: "<p>just words</p>" }));

// Data URIs in the text.
await record("a data URI as the only text", clipOf({ plain: uri("image/png", PNG) }), [true]);
await record("a data URI with spaces around it", clipOf({ plain: `  ${uri("image/png", PNG)}\n` }));
await record("a data URI inside a sentence", clipOf({ plain: `see ${uri("image/png", PNG)} here` }));
await record("a data URI in html", clipOf({ html: `<img src="${uri("image/png", PNG)}">`, plain: "" }));
await record("a data URI in html and text beside it", clipOf({ html: `<img src="${uri("image/png", PNG)}">`, plain: "caption" }));
await record("the same URI in html and in text", clipOf({ html: `<img src="${uri("image/png", PNG)}">`, plain: uri("image/png", PNG) }));
await record("a jpeg URI", clipOf({ plain: uri("image/jpeg", JPEG) }));
await record("a webp URI", clipOf({ plain: uri("image/webp", "UklGRg==") }));
await record("a gif URI gets the png extension", clipOf({ plain: uri("image/gif", "R0lGODlhAQABAAAAACw=") }));
await record("an svg URI", clipOf({ plain: uri("image/svg+xml", "PHN2Zy8+") }));
await record("a type with capitals", clipOf({ plain: uri("image/JPEG", "QUJD") }));
await record("a type with dots and dashes", clipOf({ plain: uri("image/x-icon.v2+x", "QUJD") }));
await record("a wrapped URI fails the file regex", clipOf({ plain: uri("image/png", "iVBORw0KGgo\nAAAANSUhEUgAAAAE=") }));
await record("a URI with spaces inside", clipOf({ plain: uri("image/png", "iVBO Rw0K Ggo=") }));
await record("a URI with a no-break space inside", clipOf({ plain: uri("image/png", "iVBO\u00a0Rw0K Ggo=") }));
await record("a URI with a line separator inside", clipOf({ plain: uri("image/png", "iVBO\u2028Rw0KGgo=") }));
await record("a URI with a carriage return inside", clipOf({ plain: uri("image/png", "iVBO\rRw0KGgo=") }));
await record("a URI with a paragraph separator inside", clipOf({ plain: uri("image/png", "iVBO\u2029Rw0KGgo=") }));
await record("a URI with a vertical tab and a form feed inside", clipOf({ plain: uri("image/png", "iVBO\u000bRw0K\fGgo=") }));
await record("a URI with a byte order mark inside", clipOf({ plain: uri("image/png", "iVBO\ufeffRw0KGgo=") }));
await record("a URI with a plus and a slash", clipOf({ plain: uri("image/png", "a+b/a+b/") }));
await record("a URI with a trailing line break", clipOf({ plain: `${uri("image/png", PNG)}\n` }));
await record("a URI with a trailing tab", clipOf({ plain: `${uri("image/png", PNG)}\t` }));
await record("a URI that is not base64", clipOf({ plain: "data:image/png;base64,@@@@" }));
await record("a URI with a bad length", clipOf({ plain: uri("image/png", "QQ=") }));
await record("a URI with a one character payload", clipOf({ plain: uri("image/png", "Q") }));
await record("a URI with an empty payload", clipOf({ plain: "data:image/png;base64," }));
await record("a URI of another scheme", clipOf({ plain: "data:text/plain;base64,QUJD" }));
await record("a URI without base64", clipOf({ plain: "data:image/png,QUJD" }));
await record("a URI with a capital prefix", clipOf({ plain: `DATA:image/png;base64,${PNG}` }));
await record("a URI with an upper case base64 word", clipOf({ plain: `data:image/png;BASE64,${PNG}` }));
await record("a URI with a type that ends too soon", clipOf({ plain: `data:image/;base64,${PNG}` }));
await record("a URI that eats the word after it", clipOf({ plain: `${uri("image/png", "QUJD")}\nabc def` }));
await record("html then text that both run on", clipOf({ html: uri("image/png", "QUJD"), plain: uri("image/png", "QUJD") }));
await record("a payload of spaces is an empty file", clipOf({ plain: "data:image/png;base64,   " }));
await record("a payload of one tab is an empty file", clipOf({ plain: "data:image/png;base64,\t" }));
await record("a payload of a no-break space", clipOf({ plain: "data:image/png;base64,\u00a0" }));
await record("a payload of spaces then letters", clipOf({ plain: "data:image/png;base64,  QUJD  " }));
await record(
  "a URI of the full limit",
  clipOf({ plain: ["data:image/png;base64,", { $repeat: ["AAAA", LIMIT_UNITS / 4] }] }),
);
await record(
  "a URI over the limit",
  clipOf({ plain: ["data:image/png;base64,", { $repeat: ["AAAA", LIMIT_UNITS / 4 + 1] }] }),
);
await record(
  "twelve URIs, the first ten are read",
  clipOf({
    plain: Array.from({ length: 12 }, (_, index) => uri("image/png", `QUJD${"A".repeat(index * 4)}`)).join("<br>"),
  }),
  [true, true, false, true],
);
await record(
  "twelve URIs side by side only make one",
  clipOf({
    plain: Array.from({ length: 12 }, (_, index) => uri("image/png", `QUJD${"A".repeat(index * 4)}`)).join(" x "),
  }),
);
await record(
  "URIs in html with other markup between",
  clipOf({
    html: `<p>a</p><img src="${uri("image/png", "QUJD")}"><img src='${uri("image/jpeg", "REVG")}' alt="b">`,
  }),
);
await record("the time names the file", clipOf({ plain: uri("image/png", "QUJD") }), [true], 1_800_000_000_123);
await record("a URI that fails and one that works", clipOf({ plain: `${uri("image/png", "Q")} - ${uri("image/png", "QUJD")}` }));

// The test of "only a data URI" ignores the case of the letters, and only of the ASCII letters.
const inHtml = `<img src="${uri("image/png", "QUJD")}">`;
await record("a capital URI as the text, a lower one in html", clipOf({ html: inHtml, plain: "DATA:IMAGE/PNG;BASE64,QUJD" }));
await record("a mixed case URI as the text, a lower one in html", clipOf({ html: inHtml, plain: "Data:Image/Png;Base64,QUJD" }));
await record("a long s in the word base64", clipOf({ html: inHtml, plain: "data:image/png;ba\u017fe64,QUJD" }));
await record("a dotless i in the word image", clipOf({ html: inHtml, plain: "data:\u0131mage/png;base64,QUJD" }));
await record("more text than the URI beside html", clipOf({ html: inHtml, plain: "x data:image/png;base64,QUJD" }));
await record("the URI of the text has spaces and a break", clipOf({ html: inHtml, plain: "  data:image/png;base64,QU JD\n " }));
await record("the text is only spaces beside html", clipOf({ html: inHtml, plain: " \n\t " }));
await record("the text is a URI with an equals sign inside", clipOf({ html: inHtml, plain: "data:image/png;base64,QU=JD" }));
await record("the text is a URI with a slash in its type", clipOf({ html: inHtml, plain: "data:image/a/b;base64,QUJD" }));
await record("the text is a URI without a type", clipOf({ html: inHtml, plain: "data:image/;base64,QUJD" }));
await record("the text is a URI without a payload", clipOf({ html: inHtml, plain: "data:image/png;base64," }));
await record("the text is a URI with a bad character", clipOf({ html: inHtml, plain: "data:image/png;base64,QU@JD" }));
await record("the text is a URI with a letter outside ASCII", clipOf({ html: inHtml, plain: "data:image/png;base64,QUJD\u00e9" }));
await record("the text is a URI with a dotted type", clipOf({ html: inHtml, plain: "data:image/x-icon.v2+x;base64,QUJD" }));
await record("the text is a URI with a plus and a slash", clipOf({ html: inHtml, plain: "data:image/png;base64,a+b/a+b/" }));
await record("the text is a URI with trailing equals signs", clipOf({ html: inHtml, plain: "data:image/png;base64,QQ==" }));
await record("an image file beside html and a URI as text", clipOf({ items: [item(file("a"))], html: inHtml, plain: "data:image/png;base64,QUJD" }));

// Random clipboards: a mix of the parts above, from a seed.
const r = rng(20260301);
const PAYLOADS = [
  PNG, JPEG, "QUJD", "QQ==", "QUI=", "Q", "QQ=", "AAAA", "iVBO Rw0K", "iVBO\nRw0K", "@@", "", "A".repeat(40), "a+b/a+b/",
  "iVBO\u2029Rw0K", "iVBO\u00a0Rw0K", "  QUJD  ",
];
const MIMES = ["image/png", "image/jpeg", "image/webp", "image/gif", "image/svg+xml", "image/bmp", "image/x-icon"];
const GLUE = ["", " ", "\n", "\t", "\u00a0", " and ", "\r\n", "\r", "\u2028", "\u2029", "\ufeff", "text", "AAAA"];
const randomUri = () => uri(r.pick(MIMES), r.pick(PAYLOADS));
function randomText() {
  const parts = [];
  const count = r.int(0, 3);
  for (let i = 0; i < count; i += 1) {
    parts.push(r.chance(0.7) ? randomUri() : r.pick(["hello", "caption", "a b c", "<p>x</p>", ""]));
    parts.push(r.pick(GLUE));
  }
  return parts.join("");
}
function randomHtml() {
  const parts = [];
  const count = r.int(0, 2);
  for (let i = 0; i < count; i += 1) {
    parts.push(r.chance(0.7) ? `<img src="${randomUri()}">` : r.pick(["<p>x</p>", "text", ""]));
  }
  return parts.join(r.pick(["", "\n", " "]));
}
for (let index = 0; index < 360; index += 1) {
  const count = r.int(0, 3);
  const items = [];
  const files = [];
  for (let i = 0; i < count; i += 1) {
    const def = file(`f${index}_${i}`, r.pick(["image/png", "image/jpeg", "text/plain", "application/pdf"]));
    if (r.chance(0.5)) items.push(r.chance(0.1) ? null : item(def, r.chance(0.85) ? "file" : "string"));
    else files.push(r.chance(0.1) ? null : def);
  }
  const clip = clipOf({
    items: r.chance(0.6) ? [] : items,
    files: r.chance(0.5) ? [] : files,
    html: r.chance(0.5) ? randomHtml() : "",
    plain: r.chance(0.8) ? randomText() : "",
    listOnly: r.chance(0.15),
  });
  const answers = Array.from({ length: 12 }, () => r.chance(0.75));
  await record(`random ${index}`, clip, answers, stamp + index);
}

// `atob` on its own.
const atobCases = [];
const atobOf = (input) => {
  try {
    return Buffer.from(globalThis.atob(input), "latin1").toString("hex");
  } catch (_) {
    return null;
  }
};
const ATOB_HAND = [
  "", "=", "==", "A", "AA", "AAA", "AAAA", "AA==", "AA=", "A===", "QQ==", "QQ=", "QQ", "Q", "QUJD", " Q U J D ", "Q=QQ",
  "====", "AAAA====", "AAAAA", "AAAAAA==", "AAAAAAA=", "QQ\u00a0==", "Q\nQ==", "QUJD\f", "QUJD\u000b", "QUJD\u0085", "é",
  "QUJD中", "-_", "AAAB", "AAB=", "AB==", "QUJD\r\n", "\tQUJD", "QU\u2028JD", "+/+/", "a+b/", "AAAA\u0000",
];
for (const input of ATOB_HAND) atobCases.push({ in: enc(input), out: atobOf(input) });
const ATOB_PIECES = [..."ABCabc019+/=", " ", "\n", "\t", "\f", "\r", "\u00a0", "-", "_", "é", "中", "\u0000", "="];
for (let index = 0; index < 400; index += 1) {
  const length = r.int(0, 20);
  let input = "";
  for (let i = 0; i < length; i += 1) input += r.pick(ATOB_PIECES);
  atobCases.push({ in: enc(input), out: atobOf(input) });
}

writeVectors("ui_images_paste", {
  recorded_by: "tools/golden/js/ui_images_paste.mjs",
  node: process.version,
  limit_units: LIMIT_UNITS,
  cases,
  atob: atobCases,
});
