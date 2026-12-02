// Records the rules of the image upload: `validation-utils.js` and the start of `image-upload.js`.
//
//     node tools/golden/js/ui_image_rules.mjs
//
// Writes contract/vectors/ui_image_rules.json(.gz). Replayed by
// crates/aiia-ui-core/tests/vectors_ui_image_rules.rs.
//
// The recorder runs the two real files in one Node `vm` context against a small fake page, in the
// order of the page (`validation-utils.js`, then `image-upload.js`). The page asks for no browser
// feature that a fake cannot give: a canvas that answers `toBlob` from a script, a decoder that
// answers `createImageBitmap`, `URL.createObjectURL`, timers, and a `t` that writes down what it was
// asked, so that a replay can tell the key and the arguments from the text.
//
// Sections:
//
// * `validate`: `ValidationUtils.validateImageFile` through `validateImageFile` of the page.
// * `filename`, `security`: `validateFilename` and `checkFileSecurity`, one by one.
// * `sanitize`: `sanitizeFilename` with several lengths, and `sanitizeFileName` of the page.
// * `compress`: `compressImage` with a canvas that answers from a script. Each case lists the
//   requests that the page made of the canvas and what it gave back.
// * `urls`: scripts over the registry of object URLs (create, revoke, clean up, the interval).
// * `admit`: `addImageToList` up to the point where it takes a file in: the limit of the count,
//   the checks and the duplicate.
// * `batch`: `handleFileUpload` with a list of files and a script of results for each.
// * `reasons`: `_reportImageFailure` and `_batchFailureReasons`.

import fs from "node:fs";
import path from "node:path";
import vm from "node:vm";
import { enc, PAGE_JS, rng, TRICKY_CHARS, unique, writeVectors } from "./_ui.mjs";

const VALIDATION = path.join(PAGE_JS, "validation-utils.js");
const UPLOAD = path.join(PAGE_JS, "image-upload.js");
const validationSource = fs.readFileSync(VALIDATION, "utf8");
const uploadSource = fs.readFileSync(UPLOAD, "utf8");

// The `t` of the recorder. `key{name=value,...}` with the names in order: the text shows the key and
// the arguments, and a replay builds the same text from its own.
const say = (key, params) =>
  key +
  (params !== null && typeof params === "object"
    ? `{${Object.keys(params)
        .sort()
        .map((name) => `${name}=${String(params[name])}`)
        .join(",")}}`
    : "");

function makeWorld(config = {}) {
  const log = [];
  const statuses = [];
  const intervals = new Map();
  const control = { poison: new Set(), forced: [], failCreate: false, clock: 1_000_000, urlCounter: 1, intervalCounter: 1 };
  class FakeDate {
    static now() {
      return control.clock;
    }
  }
  const sandbox = {
    console: { debug() {}, log() {}, warn() {}, error() {} },
    performance: { now: () => 0 },
    Date: FakeDate,
    URL: {
      createObjectURL() {
        if (control.failCreate) {
          control.failCreate = false;
          throw new Error("denied");
        }
        const url = control.forced.length > 0 ? control.forced.shift() : `blob:u${control.urlCounter++}`;
        log.push(["createObjectURL", url]);
        return url;
      },
      revokeObjectURL(url) {
        log.push(["revokeObjectURL", url]);
        if (control.poison.has(url)) throw new Error("revoke failed");
      },
    },
    t: say,
    showStatus: (message, level) => statuses.push([message, level]),
    AIIA_I18N: { t: say },
    module: { exports: {} },
    addEventListener() {},
    requestAnimationFrame: (callback) => {
      Promise.resolve().then(callback);
    },
    setTimeout: (callback, ms) => {
      log.push(["setTimeout", ms]);
      Promise.resolve().then(callback);
      return 0;
    },
    document: { hidden: false, addEventListener() {}, getElementById: () => null },
  };
  if (!config.no_set_interval) {
    sandbox.setInterval = (callback, ms) => {
      const id = control.intervalCounter++;
      intervals.set(id, callback);
      log.push(["setInterval", ms, id]);
      return id;
    };
    sandbox.clearInterval = (id) => {
      intervals.delete(id);
      log.push(["clearInterval", id]);
    };
  }
  sandbox.window = sandbox;
  sandbox.globalThis = sandbox;
  const context = vm.createContext(sandbox);
  vm.runInContext(validationSource, context, { filename: VALIDATION });
  vm.runInContext(uploadSource, context, { filename: UPLOAD });
  // The set of URLs in use costs the page a walk over its pictures, so the registry asks for it only
  // when a URL is old enough. The log shows when it asks.
  const inUse = sandbox._previewUrlsInUse;
  sandbox._previewUrlsInUse = () => {
    log.push(["urlsInUse"]);
    return inUse();
  };
  return { sandbox, context, log, statuses, intervals, control, exports: sandbox.module.exports };
}

const run = (world, code) => vm.runInContext(code, world.context);

const r = rng(0x1d4a6e);
const data = { recorded_by: "tools/golden/js/ui_image_rules.mjs", node: process.version };
const MiB = 1024 * 1024;

// --- the files that the checks see

const NAMES = [
  "photo.png", "a.jpg", "A.JPEG", "x", "", "image.webp", "pic.gif", "shot.bmp", "a b.png", "tab\there.png", "new\nline.png",
  "ctrl\u0001.png", "nul\u0000.png", "a<b>.png", 'q"uote.png', "c:d.png", "a|b?.png", "star*.png", ".", "..", "...", " . ",
  " .. ", "a/b.png", "a\\b.png", "../x.png", "..\\x.png", ".hidden", "a..b.png", "a...b.png", "a.b.c.png", "run.exe",
  "RUN.EXE", "x.bat", "x.cmd", "x.scr", "x.com", "x.pif", "x.vbs", "x.js", "x.jar", "x.msi", "x.dll", "x.ps1", "x.Js",
  "x.exe.png", "photo.png.exe", "a.b.exe", "a.exe.b.jpg", "a.png.js", ".exe", "exe", "a.exe ", " x.exe", "x.exe\u00a0",
  "\u0130.exe", "x.\uff25\uff38\uff25", "x.js.", "archive.tar.gz", "a.EXE.PNG", "a.b.Ps1", "😀.png", "é.png", "中文.jpg",
  ".\u0085", "\ufeff..", "\u00a0...\u3000", "a\u2028b.png", "\u00a0lead.png", "trail\u00a0.png", "a  b   c.png", " ", "  ", "\t", "a\u000bb\u000cc.png", "a\u0085b.png",
  "a\ufeffb.png", "a\u3000b.png", "a\u1680b.png", "\u0000", "\u001f.png", "x\u007f.png", "a.", "a..", "..a", "a.png.", "..png",
  `${"x".repeat(251)}.png`, `${"x".repeat(252)}.png`, `${"x".repeat(250)}.png`, "x".repeat(300), `${"😀".repeat(126)}abc`,
  `${"😀".repeat(127)}ab`, `${"😀".repeat(127)}a`, `${"y".repeat(99)}.png`, `${"y".repeat(100)}.png`, `${"y".repeat(101)}.png`,
  `${"z".repeat(98)}😀.png`, `${"z".repeat(99)}😀.png`, `${"w".repeat(97)}\u00e9😀x.png`,
];
const TYPES = [
  "image/png", "image/png", "image/jpeg", "image/jpg", "image/gif", "image/webp", "image/bmp", "image/svg+xml", "image/tiff",
  "image/heic", "application/pdf", "text/plain", "IMAGE/PNG", "image/png ", " image/png", "", undefined, "image/", "image",
];
const SIZES = [
  0, 1, 50, 99, 100, 101, 1000, 1048576, 2097152, 5242880, 10485759, 10485760, 10485761, 10485761.5, 10616832, 10878976,
  10747904, 10551296, 11010048, 12345678, 104857600, 1099511627776, 2 ** 53, -1, -100, NaN, Infinity, 99.5, 100.5, 0.5, undefined,
];

const file = (name, type, size) => ({ name, type, size });

function genFiles() {
  const files = [];
  for (const type of TYPES) for (const size of [5000, 99, 10485761]) for (const name of ["photo.png", "x.exe"]) files.push(file(name, type, size));
  for (const name of NAMES) files.push(file(name, "image/png", 5000));
  for (const size of SIZES) files.push(file("photo.png", "image/png", size));
  for (let i = 0; i < 420; i += 1) files.push(file(r.pick(NAMES), r.pick(TYPES), r.pick(SIZES)));
  files.push(null, undefined, {}, { type: "image/png" }, { name: "a.png" }, { name: "a.png", type: "image/png" }, { size: 5000 }, { name: "a.png", size: 5000 });
  files.push({ name: "a.png", type: "image/png", size: 5000, extra: 1 });
  return files;
}

// --- validate, filename, security, sanitize

const utils = makeWorld();
{
  const cases = [];
  for (const item of genFiles()) {
    const result = utils.sandbox.validateImageFile(item);
    const direct = run(utils, "ValidationUtils").validateImageFile(item);
    if (JSON.stringify(direct.errors) !== JSON.stringify(result)) throw new Error("the page must give the errors of ValidationUtils");
    if (direct.valid !== (result.length === 0)) throw new Error("valid means no errors");
    cases.push({ file: enc(item), errors: result });
  }
  data.validate = cases;

  const U = run(utils, "ValidationUtils");
  const names = unique([...NAMES, undefined, null, "a\u0000b", ...Array.from({ length: 120 }, () => randomName(r))]);
  data.filename = names.map((name) => ({ name: enc(name), errors: U.validateFilename(name) }));
  data.security = unique([...NAMES, ...Array.from({ length: 120 }, () => randomName(r))]).map((name) => ({
    name,
    errors: U.checkFileSecurity({ name }),
  }));
  data.security.push({ name: enc(undefined), errors: U.checkFileSecurity({}) });

  const sanitize = [];
  const lengths = [undefined, 0, 1, 3, 10, 100, 255];
  for (const name of unique([...NAMES, ...Array.from({ length: 160 }, () => randomName(r))])) {
    for (const length of [undefined, r.pick(lengths), r.pick(lengths)]) {
      const out = length === undefined ? U.sanitizeFilename(name) : U.sanitizeFilename(name, length);
      sanitize.push({ name, max: enc(length), out: enc(out) });
    }
    sanitize.push({ name, max: "page", out: enc(utils.sandbox.sanitizeFileName(name)) });
  }
  sanitize.push({ name: enc(undefined), max: enc(undefined), out: enc(U.sanitizeFilename(undefined)) });
  sanitize.push({ name: enc(null), max: enc(undefined), out: enc(U.sanitizeFilename(null)) });
  data.sanitize = unique(sanitize);
}

function randomName(rand) {
  let text = "";
  for (let i = 0, n = rand.int(0, 14); i < n; i += 1) text += rand.pick(TRICKY_CHARS);
  if (rand.chance(0.5)) text += rand.pick([".png", ".jpg", ".exe", ".js", ".webp", "."]);
  return text;
}

// --- compress

const squeeze = makeWorld();
const MAX_RETURN = 2 * MiB;

async function runCompress(scenario) {
  const world = squeeze;
  const requests = [];
  let draws = 0;
  let contextOptions = null;
  const answers = scenario.answers.slice();
  const ctx = {
    drawImage() {
      draws += 1;
    },
  };
  const canvas = {
    width: 0,
    height: 0,
    getContext(kind, options) {
      if (kind !== "2d") throw new Error(`unexpected context ${kind}`);
      contextOptions = options;
      return ctx;
    },
    toBlob(callback, type, quality) {
      requests.push({ type, quality, width: canvas.width, height: canvas.height, draw: draws > 0 });
      draws = 0;
      const answer = answers.length > 0 ? answers.shift() : { size: 1 };
      Promise.resolve().then(() => callback(answer === null ? null : { size: answer.size, type: answer.type === undefined ? type : answer.type }));
    },
  };
  world.sandbox.document.createElement = (tag) => {
    if (tag !== "canvas") throw new Error(`unexpected element ${tag}`);
    return canvas;
  };
  world.sandbox.File = class File {
    constructor(parts, name, options) {
      this.name = name;
      this.type = options.type;
      this.size = parts[0].size;
      this.lastModified = options.lastModified;
    }
  };
  if (scenario.decode === "fail") {
    world.sandbox.createImageBitmap = async () => {
      throw new Error("no bitmap");
    };
    world.sandbox.Image = class Image {
      set src(_value) {
        Promise.resolve().then(() => this.onerror());
      }
    };
  } else {
    world.sandbox.createImageBitmap = async () => ({ width: scenario.width, height: scenario.height, close() {} });
  }
  const source = { name: scenario.name, type: scenario.type, size: scenario.size, lastModified: scenario.last_modified };
  let out;
  try {
    const result = await world.sandbox.compressImage(source);
    out = result === source ? { kind: "original" } : { kind: "file", name: result.name, type: result.type, size: result.size, last_modified: result.lastModified };
  } catch (error) {
    out = { threw: String(error.message) };
  }
  return {
    file: enc({ name: source.name, type: source.type, size: source.size }),
    decode: scenario.decode,
    width: scenario.width,
    height: scenario.height,
    answers: enc(scenario.answers),
    alpha: contextOptions === null ? null : contextOptions.alpha,
    requests: enc(requests),
    out: enc(out),
  };
}

{
  const COMPRESS_TYPES = ["image/png", "image/jpeg", "image/jpg", "image/webp", "image/bmp", "image/gif", "image/svg+xml", "image/avif", "", "IMAGE/PNG"];
  const MAIN_TYPES = ["image/png", "image/jpeg", "image/webp", "image/bmp"];
  const COMPRESS_SIZES = [0, 1, 99, 5000, MiB, MAX_RETURN - 1, MAX_RETURN, MAX_RETURN + 1, 3_000_000, 5 * MiB - 1, 5 * MiB, 5 * MiB + 1, 8_000_000, 10 * MiB, 10 * MiB + 1, 50 * MiB];
  const DIMS = [
    [1, 1], [100, 100], [319, 319], [320, 320], [321, 200], [800, 600], [1200, 1200], [1201, 900], [1920, 1080], [1921, 1080],
    [2000, 2000], [2001, 2000], [2000, 2001], [2000, 1999], [3000, 1000], [4000, 3000], [5000, 5000], [10000, 10000], [100, 5000],
    [32767, 32767], [4000, 1000], [4001, 1000], [1999, 2001], [0, 100], [100, 0], [0, 0],
  ];
  const COMPRESS_NAMES = ["photo.png", "shot.JPG", "a b.jpeg", "x", "", ".png", "a.", "a.b.c.webp", "😀.png", `${"n".repeat(120)}.png`, "a/b.png", "a..b.png", "p\u0001q.bmp", "..", "a.png.exe", "no extension", "d.e f.g"];
  const BLOB_TYPES = [undefined, undefined, undefined, undefined, undefined, "", "image/png", "image/jpeg", "image/webp", "image/avif", "image/gif", "IMAGE/WEBP", "text/plain"];
  const answerFor = (size) => {
    const roll = r.next();
    if (roll < 0.07) return null;
    const sizes = [0, 1, 5000, size - 1, size, size + 1, MAX_RETURN - 1, MAX_RETURN, MAX_RETURN + 1, 3 * MiB, 12 * MiB, r.int(1, 12 * MiB)];
    return { size: Math.max(0, r.pick(sizes)), type: r.pick(BLOB_TYPES) };
  };
  const scriptFor = (size, stubborn) => {
    if (stubborn) return Array.from({ length: r.int(1, 12) }, () => ({ size: r.pick([3 * MiB, 4 * MiB, MAX_RETURN + 1, 9 * MiB]), type: r.chance(0.2) ? r.pick(BLOB_TYPES) : undefined }));
    return Array.from({ length: r.int(0, 6) }, () => answerFor(size));
  };
  const scenarios = [];
  let stamp = 0;
  const add = (type, size, [width, height], name, stubborn, decode = "bitmap") => {
    stamp += 1;
    scenarios.push({ name, type, size, width, height, decode, answers: scriptFor(size, stubborn), last_modified: 1_700_000_000_000 + stamp });
  };
  for (const type of MAIN_TYPES) for (const size of COMPRESS_SIZES) for (const dims of [DIMS[1], DIMS[5], DIMS[9], DIMS[15], DIMS[17], DIMS[2]]) add(type, size, dims, r.pick(COMPRESS_NAMES), false);
  for (const type of MAIN_TYPES) for (const size of [MAX_RETURN + 1, 3_000_000, 5 * MiB + 1, 12 * MiB]) for (const dims of DIMS.slice(0, 23)) add(type, size, dims, r.pick(COMPRESS_NAMES), true);
  for (let i = 0; i < 240; i += 1) add(r.pick(COMPRESS_TYPES), r.pick(COMPRESS_SIZES), r.pick(DIMS), r.pick(COMPRESS_NAMES), r.chance(0.3));
  for (const type of ["image/png", "image/jpeg"]) add(type, 5000, [800, 600], "broken.png", false, "fail");
  // 41 * 97561 is 4,000,001 pixels, one more than the area that makes a shrink harder. These two
  // cases take no random numbers, so that the cases after them stay as they were.
  for (const type of MAIN_TYPES) {
    for (const [width, height] of [[41, 97561], [97561, 41]]) {
      stamp += 1;
      scenarios.push({ name: "narrow.png", type, size: 5000, width, height, decode: "bitmap", answers: [{ size: 1000, type: undefined }], last_modified: 1_700_000_000_000 + stamp });
    }
  }
  data.compress = [];
  for (const scenario of scenarios) data.compress.push(await runCompress(scenario));
}

// --- the registry of object URLs

function performUrl(world, op) {
  const ex = world.exports;
  switch (op.op) {
    case "create": {
      if (op.url !== undefined) world.control.forced.push(op.url);
      world.control.failCreate = op.fail === true;
      const url = ex.createObjectURL({ name: "f" });
      world.control.failCreate = false;
      return { ret: url };
    }
    case "revoke":
      return { ret: ex.revokeObjectURL(op.url) === undefined ? null : "value" };
    case "cleanup_all":
      return { ret: ex.cleanupAllObjectURLs() === undefined ? null : "value" };
    case "cleanup_expired":
      return { ret: ex.cleanupExpiredObjectURLs(op.now) };
    case "start": {
      const id = ex.startPeriodicCleanup();
      return { ret: id };
    }
    case "stop":
      return { ret: ex.stopPeriodicCleanup() };
    case "visibility":
      world.sandbox.document.hidden = op.hidden;
      world.sandbox.syncObjectURLCleanupWithVisibility();
      return {};
    case "tick": {
      const live = [...world.intervals.keys()];
      if (live.length === 0) return { skipped: true };
      world.intervals.get(live[live.length - 1])();
      return {};
    }
    case "clock":
      world.control.clock = op.to;
      return {};
    case "in_use":
      run(world, `selectedImages = ${JSON.stringify(op.selected)}`);
      if (op.tasks === undefined) delete world.sandbox.taskImages;
      else world.sandbox.taskImages = JSON.parse(JSON.stringify(op.tasks));
      return {};
    case "poison":
      world.control.poison = new Set(op.urls);
      return {};
    default:
      throw new Error(`unknown op ${op.op}`);
  }
}

function snapshotUrls(world) {
  const state = world.exports._getObjectURLLifecycleState();
  return { tracked: state.trackedUrls, times: state.creationTimes, interval: state.cleanupIntervalId };
}

function runUrlScript(name, config, ops) {
  const world = makeWorld(config);
  if (config.hidden) world.sandbox.document.hidden = true;
  const steps = [];
  for (const op of ops) {
    world.log.length = 0;
    const result = performUrl(world, op);
    steps.push({ op: enc(op), ...enc(result), effects: [...world.log].map(enc), after: enc(snapshotUrls(world)) });
  }
  return { name, config: enc(config), steps };
}

{
  const MIN = 60_000;
  const C = (url, fail) => ({ op: "create", ...(url === undefined ? {} : { url }), ...(fail ? { fail } : {}) });
  const hand = [];
  hand.push(["the first URL starts the interval and the last revoke stops it", {}, [C(), C(), { op: "revoke", url: "blob:u1" }, { op: "revoke", url: "blob:u2" }, { op: "revoke", url: "blob:u2" }, C()]]);
  hand.push(["revoke of nothing", {}, [{ op: "revoke" }, { op: "revoke", url: "" }, { op: "revoke", url: null }, { op: "revoke", url: "blob:unknown" }, C(), { op: "revoke", url: "blob:u1" }]]);
  hand.push(["a page that is hidden starts no interval", { hidden: true }, [C(), C(), { op: "start" }, { op: "visibility", hidden: false }, { op: "visibility", hidden: false }, { op: "visibility", hidden: true }, { op: "start" }, { op: "stop" }, { op: "stop" }]]);
  hand.push(["a page without setInterval", { no_set_interval: true }, [C(), { op: "start" }, { op: "cleanup_expired", now: 5_000_000 }]]);
  hand.push(["an URL that is 20 minutes old", {}, [
    { op: "clock", to: 0 }, C(), { op: "clock", to: 20 * MIN }, C(), { op: "cleanup_expired", now: 20 * MIN }, { op: "cleanup_expired", now: 20 * MIN + 1 }, { op: "cleanup_expired", now: 40 * MIN + 1 }, { op: "cleanup_expired", now: 40 * MIN + 2 },
  ]]);
  hand.push(["an URL that a picture still uses does not expire", {}, [
    { op: "clock", to: 0 }, C(), C(), C(), C(), { op: "in_use", selected: [{ previewUrl: "blob:u1" }, null, {}, { previewUrl: 5 }], tasks: { a: [{ previewUrl: "blob:u3" }], b: "text", c: [{ previewUrl: "blob:u3" }, { previewUrl: "blob:u9" }] } },
    { op: "cleanup_expired", now: 30 * MIN }, { op: "in_use", selected: [], tasks: undefined }, { op: "cleanup_expired", now: 30 * MIN }, { op: "cleanup_expired", now: 30 * MIN },
  ]]);
  hand.push(["a task list that is not an object", {}, [
    { op: "clock", to: 0 }, C(), { op: "in_use", selected: [{ previewUrl: "blob:u1" }], tasks: null }, { op: "cleanup_expired", now: 30 * MIN }, { op: "in_use", selected: [], tasks: [[{ previewUrl: "blob:u1" }]] }, { op: "cleanup_expired", now: 31 * MIN },
  ]]);
  hand.push(["a revoke that fails keeps the URL", {}, [C(), C(), { op: "poison", urls: ["blob:u1"] }, { op: "revoke", url: "blob:u1" }, { op: "cleanup_all" }, { op: "poison", urls: [] }, { op: "cleanup_all" }]]);
  hand.push(["a failing expiry", {}, [
    { op: "clock", to: 0 }, C(), C(), C(), { op: "poison", urls: ["blob:u2"] }, { op: "cleanup_expired", now: 21 * MIN }, { op: "poison", urls: [] }, { op: "cleanup_expired", now: 21 * MIN },
  ]]);
  hand.push(["a creation that fails changes nothing", {}, [C(undefined, true), { op: "start" }, C(), C(undefined, true), { op: "revoke", url: "blob:u1" }]]);
  hand.push(["the same URL twice keeps its place and takes the new time", {}, [
    { op: "clock", to: 5 }, C("blob:same"), C("blob:x"), { op: "clock", to: 9 }, C("blob:same"), { op: "revoke", url: "blob:same" }, { op: "revoke", url: "blob:x" },
  ]]);
  hand.push(["the interval", {}, [
    { op: "clock", to: 0 }, C(), C(), { op: "clock", to: 21 * MIN }, { op: "tick" }, { op: "tick" }, { op: "clock", to: 50 * MIN }, { op: "tick" }, { op: "stop" }, { op: "tick" }, { op: "start" }, { op: "start" },
  ]]);
  hand.push(["visibility brings the expiry and the interval back", { hidden: true }, [
    { op: "clock", to: 0 }, C(), { op: "clock", to: 30 * MIN }, { op: "visibility", hidden: false }, { op: "visibility", hidden: false }, { op: "visibility", hidden: true }, { op: "clock", to: 60 * MIN }, { op: "visibility", hidden: false },
  ]]);
  hand.push(["clean up all", {}, [C(), C(), C(), { op: "cleanup_all" }, { op: "cleanup_all" }, { op: "start" }, C(), { op: "stop" }, { op: "cleanup_all" }]]);
  hand.push(["a stop with nothing running, and an expiry of nothing", {}, [{ op: "stop" }, { op: "cleanup_expired", now: 1 }, { op: "cleanup_expired" }, { op: "start" }]]);
  hand.push(["a hidden page with URLs, cleaned up and revoked", { hidden: true }, [C(), C(), { op: "cleanup_expired", now: 99_000_000 }, { op: "revoke", url: "blob:u1" }, { op: "revoke", url: "blob:u2" }]]);

  data.urls = hand.map(([name, config, ops]) => runUrlScript(name, config, ops));

  const randomOp = (rand, made) => {
    const roll = rand.next();
    if (roll < 0.26) return C(rand.chance(0.15) ? rand.pick(["blob:same", "blob:u1", "blob:u2"]) : undefined, rand.chance(0.07));
    if (roll < 0.4) return { op: "revoke", url: rand.pick(["blob:u1", "blob:u2", "blob:u3", "blob:u4", "blob:same", "", null, "blob:none"]) };
    if (roll < 0.46) return { op: "cleanup_all" };
    if (roll < 0.62) return { op: "cleanup_expired", now: rand.pick([0, 10 * MIN, 20 * MIN, 20 * MIN + 1, 45 * MIN, 90 * MIN, 1e12]) };
    if (roll < 0.68) return { op: "start" };
    if (roll < 0.72) return { op: "stop" };
    if (roll < 0.78) return { op: "visibility", hidden: rand.chance(0.5) };
    if (roll < 0.84) return { op: "tick" };
    if (roll < 0.9) return { op: "clock", to: rand.pick([0, 5 * MIN, 21 * MIN, 25 * MIN, 41 * MIN, 100 * MIN]) };
    if (roll < 0.96) {
      const some = () => rand.pick(["blob:u1", "blob:u2", "blob:u3", "blob:same"]);
      return { op: "in_use", selected: rand.chance(0.8) ? [{ previewUrl: some() }, rand.pick([null, {}, { previewUrl: 5 }])] : [], tasks: rand.pick([undefined, { a: [{ previewUrl: some() }] }, null, {}]) };
    }
    return { op: "poison", urls: rand.chance(0.5) ? [] : [some2(rand)] };
  };
  const some2 = (rand) => rand.pick(["blob:u1", "blob:u2", "blob:u3"]);
  for (let i = 0; i < 60; i += 1) {
    const rand = rng(0x5100 + i * 104729);
    const config = rand.chance(0.15) ? { no_set_interval: true } : rand.chance(0.2) ? { hidden: true } : {};
    const ops = Array.from({ length: 14 }, () => randomOp(rand));
    data.urls.push(runUrlScript(`random ${i}`, config, ops));
  }
}

// --- addImageToList: the checks before a file is taken in

const intake = makeWorld();
intake.sandbox.compressImage = async (picked) => picked;
intake.sandbox.renderImagePreview = () => {};
intake.sandbox.updateImageCounter = () => {};
intake.sandbox.updateImagePreviewVisibility = () => {};

async function admit(selected, picked) {
  intake.statuses.length = 0;
  run(intake, `selectedImages = ${JSON.stringify(selected)}`);
  const ok = await intake.sandbox.addImageToList(picked);
  const length = run(intake, "selectedImages.length");
  return { selected: enc(selected), file: enc(picked), ok, added: length - selected.length, statuses: enc(intake.statuses.map((entry) => [...entry])) };
}

{
  const stamp = 1_700_000_000_000;
  const item = (name, size, extra = {}) => ({ id: 1, name, size, lastModified: stamp, ...extra });
  const picked = (name, type, size, modified = stamp) => ({ name, type, size, lastModified: modified });
  const GOOD = picked("photo.png", "image/png", 5000);
  const cases = [];
  const many = (count) => Array.from({ length: count }, (_, i) => item(`n${i}.png`, 5000 + i));
  for (const count of [0, 1, 9, 10, 11, 12]) cases.push([many(count), GOOD]);
  for (const count of [9, 10]) cases.push([many(count), picked("x.exe", "image/png", 5000)]);
  for (const count of [0, 9, 10]) cases.push([many(count), null], [many(count), undefined]);
  cases.push([[item("photo.png", 5000)], GOOD]);
  cases.push([[item("photo.png", 5000, { originalSize: 9000 })], GOOD]);
  cases.push([[item("photo.png", 5000, { originalSize: 5000 })], GOOD]);
  cases.push([[item("photo.png", 100, { originalSize: 5000 })], GOOD]);
  cases.push([[item("photo.png", 5000, { originalSize: 100 })], GOOD]);
  cases.push([[item("photo.png", 5000, { lastModified: stamp + 1 })], GOOD]);
  cases.push([[item("other.png", 5000)], GOOD]);
  cases.push([[item("Photo.png", 5000)], GOOD]);
  cases.push([[{ id: 1, name: "photo.png", size: 5000 }], picked("photo.png", "image/png", 5000, undefined)]);
  cases.push([[{ id: 1, name: "photo.png", size: 5000, lastModified: 0 }], picked("photo.png", "image/png", 5000, -0)]);
  cases.push([[item("a.png", 1), item("photo.png", 5000), item("b.png", 2)], GOOD]);
  for (let i = 0; i < 260; i += 1) {
    const count = r.pick([0, 0, 1, 2, 3, 8, 9, 10, 11]);
    const selected = Array.from({ length: count }, (_, k) => {
      const base = r.chance(0.35) ? { name: "photo.png", size: 5000 } : { name: r.pick(NAMES.slice(0, 20)), size: r.pick([100, 5000, 6000, 12345]) };
      return { id: k + 1, ...base, lastModified: r.pick([stamp, stamp, stamp + 1]), ...(r.chance(0.3) ? { originalSize: r.pick([100, 5000, 9000]) } : {}) };
    });
    const f = r.chance(0.5) ? picked("photo.png", "image/png", r.pick([5000, 5000, 100, 99]), r.pick([stamp, stamp, stamp + 1])) : picked(r.pick(NAMES), r.pick(TYPES), r.pick(SIZES), r.pick([stamp, stamp + 1]));
    cases.push([selected, f]);
  }
  data.admit = [];
  for (const [selected, f] of cases) data.admit.push(await admit(selected, f));
}

// --- handleFileUpload: the summary of a batch

const batchWorld = makeWorld();

async function runBatch(spec) {
  const world = batchWorld;
  world.statuses.length = 0;
  world.log.length = 0;
  const files = [];
  const calls = [];
  spec.files.forEach((entry, index) => {
    files.push(entry.same_as !== undefined ? files[entry.same_as] : { name: entry.name, index });
  });
  world.sandbox.addImageToList = async (picked) => {
    const entry = spec.files[picked.index];
    calls.push(picked.index);
    if (entry.report) world.sandbox._reportImageFailure(picked, entry.report.message, entry.report.reason);
    if (entry.throws) throw new Error("boom");
    return entry.ok;
  };
  world.sandbox.updateImagePreviewVisibility = () => {};
  await world.sandbox.handleFileUpload(spec.none ? null : files);
  return {
    files: enc(spec.files),
    calls,
    timeouts: world.log.filter((entry) => entry[0] === "setTimeout").map((entry) => entry[1]),
    statuses: enc(world.statuses.map((entry) => [...entry])),
  };
}

{
  const REASONS = [undefined, undefined, "", "too big", "not an image", "bad name", "a; b", "x", "y", "z", "same", "same", "😀 reason", " "];
  const MESSAGES = ["failed one", "failed two", "图片处理失败：x", "same message", ""];
  const entry = (name) => {
    const roll = r.next();
    if (roll < 0.35) return { name, ok: true };
    if (roll < 0.45) return { name, ok: false, throws: true, ...(r.chance(0.5) ? { report: { message: r.pick(MESSAGES), reason: r.pick(REASONS) } } : {}) };
    if (roll < 0.55) return { name, ok: false };
    return { name, ok: false, report: { message: r.pick(MESSAGES), reason: r.pick(REASONS) } };
  };
  const specs = [{ files: [], none: false }, { files: [], none: true }];
  for (const count of [1, 2, 3, 4, 5, 6, 7, 9, 10, 11]) {
    for (let k = 0; k < 8; k += 1) {
      const files = Array.from({ length: count }, (_, i) => entry(r.chance(0.1) ? "" : `f${i}.png`));
      if (count > 1 && r.chance(0.25)) files[r.int(1, count - 1)] = { same_as: r.int(0, 0), ...entry("dup") };
      specs.push({ files });
    }
  }
  for (const count of [1, 2, 4, 7]) {
    specs.push({ files: Array.from({ length: count }, (_, i) => ({ name: `s${i}.png`, ok: true })) });
    specs.push({ files: Array.from({ length: count }, (_, i) => ({ name: `s${i}.png`, ok: false, report: { message: `m${i}`, reason: `r${i}` } })) });
    specs.push({ files: Array.from({ length: count }, (_, i) => ({ name: `s${i}.png`, ok: false, report: { message: `m${i}`, reason: "same" } })) });
    specs.push({ files: Array.from({ length: count }, (_, i) => ({ name: `s${i}.png`, ok: false })) });
  }
  specs.push({ files: Array.from({ length: 6 }, (_, i) => ({ name: `d${i}.png`, ok: false, report: { message: "m", reason: `r${i % 5}` } })) });
  specs.push({ files: Array.from({ length: 5 }, (_, i) => ({ name: `d${i}.png`, ok: false, report: { message: "m", reason: `r${i}` } })) });
  specs.push({ files: Array.from({ length: 4 }, (_, i) => ({ name: `d${i}.png`, ok: false, report: { message: "m", reason: `r${i}` } })) });
  specs.push({ files: Array.from({ length: 3 }, (_, i) => ({ name: `d${i}.png`, ok: false, report: { message: "m", reason: `r${i}` } })) });
  // A file that failed with neither a reason nor a message keeps the empty text, which is no reason.
  specs.push({ files: [{ name: "e.png", ok: false, report: { message: "", reason: undefined } }] });
  specs.push({ files: [{ name: "e.png", ok: false, report: { message: "", reason: "" } }] });
  data.batch = [];
  for (const spec of specs) data.batch.push({ none: spec.none === true, ...(await runBatch(spec)) });
}

// --- the reason that is kept for a file

{
  const world = makeWorld();
  const reasons = run(world, "_failureReasonByFile");
  const POOL = [undefined, undefined, "", "a", "b", "c", "d", "e", "a; b", "a", "…", "x y", "😀", " ", "0"];
  const MSG = ["msg", "", "other msg"];
  const cases = [];
  const one = (rand) => {
    const roll = rand.next();
    if (roll < 0.2) return null;
    return { message: rand.pick(MSG), reason: rand.pick(POOL) };
  };
  for (const count of [0, 1, 2, 3, 4, 5, 6, 8]) {
    for (let k = 0; k < 28; k += 1) {
      const entries = Array.from({ length: count }, () => one(r));
      const files = entries.map(() => ({}));
      if (count > 2 && r.chance(0.3)) files[count - 1] = files[0];
      files.forEach((picked, index) => {
        const reported = entries[index];
        if (reported !== null) world.sandbox._reportImageFailure(picked, reported.message, reported.reason);
      });
      cases.push({
        entries: enc(entries),
        same_last_as_first: count > 2 && files[count - 1] === files[0],
        kept: files.map((picked) => enc(reasons.get(picked))),
        out: world.sandbox._batchFailureReasons(files),
      });
    }
  }
  data.reasons = cases;
}

const text = JSON.stringify(data);
if (process.env.AIIA_SIZES) {
  for (const [name, value] of Object.entries(data)) console.error(name.padEnd(12), String(JSON.stringify(value).length).padStart(9), Array.isArray(value) ? value.length : "");
}
if (text.includes("is not defined")) throw new Error("the page threw a ReferenceError");

writeVectors("ui_image_rules", data);
