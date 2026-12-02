// Records the picture list of the composer: `selectedImages` of `image-upload.js` and the copies
// that a task switch parks in `taskImages` of `multi_task.js`.
//
//     node tools/golden/js/ui_images_list.mjs
//
// Writes contract/vectors/ui_images_list.json(.gz). Replayed by
// crates/aiia-ui-core/tests/vectors_ui_images_list.rs.
//
// The recorder runs the real `image-upload.js` and `validation-utils.js` in one Node `vm` context
// against a small fake page. What the page asks of the browser is answered from a script: the
// compression of a file is a promise that the script settles, and `createObjectURL`, the timers
// and the frames are stand-ins. The three functions of `multi_task.js` that park, clear and
// restore the composer are written out here from lines 411 to 516 of that file, because loading
// the whole of it would need the whole page.
//
// Every effect that a function has on the page goes into a log in the order it happens, so the
// replay can tell the order from the set. After each step the recorder writes the list of the
// composer and every parked list, item by item.
//
// A script is a list of steps. A step names an operation and gives what it did: the effects, the
// value it returned, and the state after it. Scripts are of two kinds: ones written by hand for
// the cases that matter, and ones that a seeded generator makes from the state that the world
// is in, so that the sequences that nobody thought of are recorded too.

import fs from "node:fs";
import path from "node:path";
import vm from "node:vm";
import { enc, PAGE_JS, rng, writeVectors } from "./_ui.mjs";

const UPLOAD = path.join(PAGE_JS, "image-upload.js");
const VALIDATION = path.join(PAGE_JS, "validation-utils.js");
const uploadSource = fs.readFileSync(UPLOAD, "utf8");
const validationSource = fs.readFileSync(VALIDATION, "utf8");

// The `t` of the recorder: `key{name=value,...}` with the names in order, so that a replay builds
// the same text from its own key and arguments.
const say = (key, params) =>
  key +
  (params !== null && typeof params === "object"
    ? `{${Object.keys(params)
        .sort()
        .map((name) => `${name}=${String(params[name])}`)
        .join(",")}}`
    : "");

// Lets every promise reaction that is ready run, and the ones they start.
const settle = async () => {
  for (let i = 0; i < 40; i += 1) await Promise.resolve();
};

// Ids are `Date.now() + Math.random()`. The clock moves by one millisecond for each step and the
// random numbers come from a fixed list, so that every id is the same on every run.
const RANDOMS = [0.5, 0.25, 0.75, 0.125, 0.625, 0.375, 0.875, 0.0625, 0.5625, 0.3125, 0.8125, 0.1875];
const CLOCK_START = 1_700_000_000_000;
const WAIT_MS = 10000;

function makeWorld() {
  const log = [];
  const timers = new Map();
  const control = { clock: CLOCK_START, randomAt: 0, urlSeq: 1, failCreate: 0, timerSeq: 1, active: null };
  class FakeDate {
    static now() {
      return control.clock;
    }
  }
  const sandbox = {
    console: { debug() {}, log() {}, warn() {}, error() {} },
    performance: { now: () => 0 },
    Date: FakeDate,
    Math: Object.assign(Object.create(Math), { random: () => RANDOMS[control.randomAt++ % RANDOMS.length] }),
    t: say,
    showStatus: (message, level) => log.push(["status", message, level]),
    AIIA_I18N: { t: say },
    module: { exports: {} },
    taskImages: {},
    requestAnimationFrame: (callback) => {
      Promise.resolve().then(callback);
    },
    // The timers are not logged: the wait of an answer is checked on the page side with a manual
    // scheduler. They are kept so that a step can fire the one of the wait.
    setTimeout: (callback, ms) => {
      const id = control.timerSeq++;
      timers.set(id, { callback, ms });
      return id;
    },
    clearTimeout: (id) => {
      timers.delete(id);
    },
    setInterval: () => 0,
    clearInterval: () => {},
    document: {
      hidden: false,
      addEventListener: () => {},
      getElementById: (id) => {
        if (id === "image-previews") return { container: true };
        if (id.startsWith("preview-")) return { remove: () => log.push(["removePreview", id.slice("preview-".length)]) };
        return null;
      },
    },
    DOMSecurity: { clearContent: () => log.push(["clearPreviews"]) },
    addEventListener: () => {},
  };
  sandbox.window = sandbox;
  sandbox.globalThis = sandbox;
  const context = vm.createContext(sandbox);
  vm.runInContext(validationSource, context, { filename: VALIDATION });
  vm.runInContext(uploadSource, context, { filename: UPLOAD });
  const run = (code) => vm.runInContext(code, context);
  // The page functions that draw, or that touch the registry of object URLs, are replaced by ones
  // that write down the call. Their own code is recorded by `ui_image_rules.mjs`.
  sandbox.renderImagePreview = (item, loading = false) => log.push(["render", String(item.id), loading === true]);
  sandbox.updateImageCounter = () => log.push(["counter", run("selectedImages.length")]);
  sandbox.updateImagePreviewVisibility = () => log.push(["visibility", run("selectedImages.length") > 0]);
  sandbox.createObjectURL = (file) => {
    if (control.failCreate > 0) {
      control.failCreate -= 1;
      log.push(["createObjectURL", file.tag, null]);
      return null;
    }
    const url = `blob:l${control.urlSeq++}`;
    log.push(["createObjectURL", file.tag, url]);
    return url;
  };
  sandbox.revokeObjectURL = (url) => log.push(["revokeObjectURL", url]);
  const world = {
    sandbox,
    log,
    control,
    timers,
    run,
    files: new Map(),
    compressions: new Map(),
    waits: new Map(),
    lastId: new Map(),
    currentAdd: null,
  };
  // `compress` is asked once for each file that is taken in. The script answers later, by the tag
  // of the file; a file that is added again while an earlier try is still open queues behind it.
  sandbox.compressImage = (file) =>
    new Promise((resolve, reject) => {
      if (!world.compressions.has(file.tag)) world.compressions.set(file.tag, []);
      // The item was pushed just before the compression started, so it is the last of the list.
      const listed = run("selectedImages");
      const item = listed[listed.length - 1];
      world.compressions.get(file.tag).push({ resolve, reject, add: world.currentAdd, item });
      log.push(["compress", file.tag]);
    });
  return world;
}

const snapItem = (item) => ({
  id: String(item.id),
  name: item.name,
  size: item.size,
  originalSize: item.originalSize,
  file: item.file ? item.file.tag : null,
  previewUrl: item.previewUrl,
  processing: Boolean(item.processing),
  timestamp: item.timestamp,
  lastModified: item.lastModified,
});

function snapshot(world) {
  const parked = {};
  for (const key of Object.keys(world.sandbox.taskImages)) {
    parked[key] = Array.from(world.sandbox.taskImages[key], snapItem);
  }
  return { composer: world.run("selectedImages").map(snapItem), parked };
}

// What `collectImagesForTask` of `multi_task.js` (line 3575) does, with the active task of the world.
function collectImagesForTask(world, taskId) {
  const source = taskId === world.control.active ? world.run("selectedImages") : world.sandbox.taskImages[taskId];
  const images = [];
  const count = source && Number.isFinite(source.length) ? source.length : 0;
  for (let index = 0; index < count; index += 1) {
    if (!(index in source)) continue;
    const image = source[index];
    if (image && image.file) images.push(image);
  }
  return images;
}

// `cloneTaskImagesForState` of `multi_task.js` (line 411).
function cloneImages(images) {
  const count = images && Number.isFinite(images.length) ? images.length : 0;
  const cloned = new Array(count);
  for (let index = 0; index < count; index += 1) {
    if (!(index in images)) continue;
    cloned[index] = { ...images[index] };
  }
  return cloned;
}

function fileFor(world, tag, spec) {
  if (!world.files.has(tag)) world.files.set(tag, { ...spec, tag });
  return world.files.get(tag);
}

const describeWaited = (list) =>
  Array.from({ length: list.length }, (_, index) => (index in list ? snapItem(list[index]) : "hole"));

async function perform(world, op, specs) {
  const { sandbox, control, log } = world;
  switch (op.op) {
    case "add": {
      const file = fileFor(world, op.file, specs[op.file]);
      const before = world.run("selectedImages").map((item) => String(item.id));
      const entry = { done: false, value: undefined };
      world.currentAdd = entry;
      sandbox.addImageToList(file).then((value) => {
        entry.done = true;
        entry.value = value;
      });
      world.currentAdd = null;
      await settle();
      const created = world.run("selectedImages").filter((item) => !before.includes(String(item.id)));
      if (created.length > 0) world.lastId.set(op.file, created[0].id);
      return {
        op: { ...op, now: control.clock, id: created.length > 0 ? String(created[0].id) : null },
        extra: entry.done ? { ret: entry.value } : {},
      };
    }
    case "finish": {
      const queue = world.compressions.get(op.file);
      const pending = queue.splice(op.nth ?? 0, 1)[0];
      const file = world.files.get(op.file);
      if (op.result === "fail") pending.reject(new Error(op.message));
      else if (op.result === "same") pending.resolve(file);
      else pending.resolve({ name: file.name, type: file.type, size: op.size, lastModified: file.lastModified, tag: `${file.tag}~` });
      await settle();
      return { op, extra: { ret: pending.add.done ? pending.add.value : "pending" } };
    }
    case "remove": {
      // `of` names the file whose picture goes: the page passes the id as a number, as the button
      // of the thumbnail does, and `as: "text"` passes the same id as text, which `==` also matches.
      if (op.of === undefined) {
        sandbox.removeImage(op.id);
        return { op, extra: {} };
      }
      const live = world.run("selectedImages").find((item) => item.name === specs[op.of].name);
      const id = live ? live.id : world.lastId.get(op.of);
      sandbox.removeImage(op.as === "text" ? String(id) : id);
      return { op: { op: "remove", id: String(id) }, extra: {} };
    }
    case "clear":
      sandbox.clearAllImages();
      return { op, extra: {} };
    case "park":
      sandbox.taskImages[op.task] = cloneImages(world.run("selectedImages"));
      return { op, extra: {} };
    case "clear_composer":
      // `clearComposerInputs` (multi_task.js line 461).
      world.run("selectedImages = []");
      log.push(["clearPreviews"]);
      sandbox.updateImageCounter();
      sandbox.updateImagePreviewVisibility();
      return { op, extra: {} };
    case "restore": {
      // `restoreComposerInputs` (multi_task.js line 479).
      const parked = sandbox.taskImages[op.task];
      if (parked && parked.length > 0) {
        sandbox.__restored = cloneImages(parked);
        world.run("selectedImages = __restored");
        log.push(["clearPreviews"]);
        const restored = world.run("selectedImages");
        for (let index = 0; index < restored.length; index += 1) {
          if (!(index in restored)) continue;
          sandbox.renderImagePreview(restored[index], false);
        }
        sandbox.updateImageCounter();
        sandbox.updateImagePreviewVisibility();
      }
      return { op, extra: {} };
    }
    case "drop_task":
      delete sandbox.taskImages[op.task];
      return { op, extra: {} };
    case "activate":
      control.active = op.task;
      return { op, extra: {} };
    case "collect":
      return { op, extra: { ret: describeWaited(collectImagesForTask(world, op.task)) } };
    case "fail_next_create":
      control.failCreate += 1;
      return { op, extra: {} };
    case "wait_start": {
      const list = op.of === "composer" ? world.run("selectedImages") : collectImagesForTask(world, op.of.task);
      const entry = { done: false, value: undefined };
      world.waits.set(op.name, entry);
      // The answer uses what the wait gives at once, so the items are read when the wait ends. A
      // later step may still change the objects.
      sandbox.waitForImageProcessing(list).then((value) => {
        entry.done = true;
        entry.value = describeWaited(value);
      });
      await settle();
      return { op, extra: { waiting: !entry.done } };
    }
    case "fire_timeout":
      for (const [id, timer] of [...world.timers]) {
        if (timer.ms !== WAIT_MS) continue;
        world.timers.delete(id);
        timer.callback();
      }
      await settle();
      return { op, extra: {} };
    case "wait_end": {
      await settle();
      const entry = world.waits.get(op.name);
      return { op, extra: { ret: entry.done ? entry.value : "pending" } };
    }
    default:
      throw new Error(`unknown op ${op.op}`);
  }
}

async function step(world, specs, raw) {
  world.control.clock += 1;
  world.log.length = 0;
  const done = await perform(world, raw, specs);
  return { op: enc(done.op), effects: enc([...world.log]), ...enc(done.extra), after: enc(snapshot(world)) };
}

const stamp = 1_700_000_000_000;
const pic = (name, size, extra = {}) => ({ name, type: "image/png", size, lastModified: stamp, ...extra });
const half = (size) => Math.max(1, Math.floor(size / 2));
const ADD = (file) => ({ op: "add", file });
const OK = (file, size, nth) => ({ op: "finish", file, result: "ok", size, ...(nth === undefined ? {} : { nth }) });
const SAME = (file) => ({ op: "finish", file, result: "same" });
const FAIL = (file, message = "boom") => ({ op: "finish", file, result: "fail", message });
const REMOVE = (file, as) => ({ op: "remove", of: file, ...(as ? { as } : {}) });
const PARK = (task) => ({ op: "park", task });
const RESTORE = (task) => ({ op: "restore", task });
const CLEAR_COMPOSER = { op: "clear_composer" };
const WAIT = (name, of = "composer") => ({ op: "wait_start", name, of });
const WAIT_END = (name) => ({ op: "wait_end", name });
const TIMEOUT = { op: "fire_timeout" };

const scripts = [];
const script = async (name, specs, ops) => {
  const world = makeWorld();
  const steps = [];
  for (const raw of ops) steps.push(await step(world, specs, raw));
  scripts.push({ name, files: enc(specs), steps });
};

const S = { a: pic("a.png", 5000), b: pic("b.png", 6000), c: pic("c.png", 7000), d: pic("d.png", 8000) };

await script("one file is taken in and shrunk", S, [ADD("a"), OK("a", 2500)]);
await script("a file that is kept as it is", S, [ADD("a"), SAME("a")]);
await script("two files are taken in before either is shrunk", S, [ADD("a"), ADD("b"), OK("b", 3000), OK("a", 2500)]);
await script("a failed file leaves nothing behind", S, [ADD("a"), FAIL("a", "image data is damaged"), ADD("b"), OK("b", 3000)]);
await script("a failure with an empty message", S, [ADD("a"), FAIL("a", ""), ADD("b"), FAIL("b", "boom")]);
await script("a picture is removed while it is shrunk", S, [ADD("a"), REMOVE("a"), OK("a", 2500), ADD("b"), OK("b", 3000)]);
await script("a switch away and back while a file is shrunk", S, [ADD("a"), PARK("T1"), CLEAR_COMPOSER, RESTORE("T1"), OK("a", 2500)]);
await script("a switch away while a file is shrunk, and no switch back", S, [ADD("a"), PARK("T1"), CLEAR_COMPOSER, OK("a", 2500), RESTORE("T1")]);
await script("a failure after a switch away and back", S, [ADD("a"), PARK("T1"), CLEAR_COMPOSER, RESTORE("T1"), FAIL("a", "decode failed")]);
await script("a failure after a switch away", S, [ADD("a"), PARK("T1"), CLEAR_COMPOSER, FAIL("a", "decode failed"), RESTORE("T1")]);
await script("a failure of a picture that the user removed", S, [ADD("a"), REMOVE("a"), FAIL("a", "late failure")]);
await script("the preview URL cannot be made", S, [ADD("a"), { op: "fail_next_create" }, OK("a", 2500), ADD("b"), OK("b", 3000)]);
await script("the preview URL of a copy cannot be made", S, [
  ADD("a"), PARK("T1"), CLEAR_COMPOSER, RESTORE("T1"), { op: "fail_next_create" }, OK("a", 2500),
]);
await script("remove one and clear all", S, [
  ADD("a"), OK("a", 2500), ADD("b"), OK("b", 3000), ADD("c"), OK("c", 3500), REMOVE("b"), { op: "clear" }, { op: "clear" },
]);
await script("remove an id that is not there", S, [ADD("a"), OK("a", 2500), { op: "remove", id: "nope" }, { op: "remove", id: "" }]);
await script("an id that is loosely equal", S, [ADD("a"), OK("a", 2500), REMOVE("a", "text")]);
const MANY = Object.fromEntries("abcdefghijk".split("").map((tag, index) => [tag, pic(`${tag}.png`, 1000 + index)]));
await script("the list is full", MANY, "abcdefghijk".split("").map(ADD));
await script(
  "a refused file changes nothing",
  {
    a: pic("a.png", 5000),
    x: { name: "x.exe", type: "image/png", size: 5000, lastModified: stamp },
    g: { name: "g.gif", type: "application/pdf", size: 5000, lastModified: stamp },
  },
  [ADD("x"), ADD("g"), ADD("a"), ADD("a"), OK("a", 2500)],
);
await script("the same file twice", S, [ADD("a"), OK("a", 2500), ADD("a")]);
await script("a file added again after its picture was removed", S, [
  ADD("a"), REMOVE("a"), ADD("a"), OK("a", 2500, 0), OK("a", 2600, 0),
]);
await script("the answer waits for a file that is shrunk", S, [
  ADD("a"), ADD("b"), OK("b", 3000), WAIT("w"), OK("a", 2500), WAIT_END("w"),
]);
await script("the answer waits and nothing is pending", S, [ADD("a"), OK("a", 2500), WAIT("w"), WAIT_END("w")]);
await script("the answer gives up after the wait", S, [
  ADD("a"), ADD("b"), OK("b", 3000), WAIT("w"), TIMEOUT, WAIT_END("w"), OK("a", 2500),
]);
await script("the answer waits for a picture that is removed meanwhile", S, [
  ADD("a"), ADD("b"), WAIT("w"), REMOVE("a"), OK("a", 2500), OK("b", 3000), WAIT_END("w"),
]);
await script("a picture that is removed after it was shrunk is still sent", S, [
  ADD("a"), ADD("b"), WAIT("w"), OK("a", 2500), REMOVE("a"), OK("b", 3000), WAIT_END("w"),
]);
await script("the answer waits for a picture that fails", S, [
  ADD("a"), ADD("b"), OK("b", 3000), WAIT("w"), FAIL("a", "decode failed"), WAIT_END("w"),
]);
await script("the answer waits across a switch", S, [
  ADD("a"), ADD("b"), WAIT("w"), PARK("T1"), CLEAR_COMPOSER, RESTORE("T1"), OK("a", 2500), OK("b", 3000), WAIT_END("w"),
]);
await script("the answer waits across a switch and gives up", S, [
  ADD("a"), ADD("b"), WAIT("w"), PARK("T1"), CLEAR_COMPOSER, RESTORE("T1"), OK("b", 3000), TIMEOUT, WAIT_END("w"),
]);
await script("the countdown of another task waits for its pictures", S, [
  ADD("a"), ADD("b"), OK("b", 3000), PARK("T1"), CLEAR_COMPOSER, WAIT("w", { task: "T1" }), OK("a", 2500), WAIT_END("w"),
]);
await script("the countdown of another task waits and times out", S, [
  ADD("a"), PARK("T1"), CLEAR_COMPOSER, WAIT("w", { task: "T1" }), TIMEOUT, WAIT_END("w"),
]);
await script("a parked copy that the shrink missed gives way to the item of the composer", S, [
  ADD("a"), PARK("T1"), OK("a", 2500), WAIT("w", { task: "T1" }), WAIT_END("w"),
]);
await script("a parked copy that the shrink missed is sent when the composer lost the item", S, [
  ADD("a"), PARK("T1"), OK("a", 2500), REMOVE("a"), WAIT("w", { task: "T1" }), WAIT_END("w"),
]);
await script("the pictures of one task", S, [
  { op: "activate", task: "T1" }, ADD("a"), OK("a", 2500), ADD("b"), { op: "collect", task: "T1" }, PARK("T1"),
  { op: "collect", task: "T2" }, { op: "activate", task: "T2" }, CLEAR_COMPOSER, { op: "collect", task: "T1" }, { op: "collect", task: "T2" },
]);
await script("restore of an empty parked list leaves the composer alone", S, [
  ADD("a"), OK("a", 2500), PARK("T0"), RESTORE("T9"), RESTORE("T0"), { op: "drop_task", task: "T0" }, RESTORE("T0"),
]);
await script("a parked copy of a finished picture shares its URL", S, [
  ADD("a"), OK("a", 2500), PARK("T1"), CLEAR_COMPOSER, RESTORE("T1"), REMOVE("a"),
]);
await script("a switch hands a copy to each task", S, [
  ADD("a"), PARK("T1"), CLEAR_COMPOSER, ADD("b"), PARK("T2"), CLEAR_COMPOSER, RESTORE("T1"), OK("a", 2500), OK("b", 3000), RESTORE("T2"),
]);

// Scripts that a seeded generator makes. It looks at the world before each step, so that most
// steps do something: a compression is finished only when one is open, a picture is removed
// when one is listed. A wait on the parked list of a task keeps that task from being parked or
// dropped until the wait is over, which the page port documents as its one difference.
const POOL = {
  ...Object.fromEntries("abcdefghijklmn".split("").map((tag, index) => [tag, pic(`${tag}.png`, 3000 + index * 700)])),
  a2: pic("a.png", 3000),
  x: { name: "x.exe", type: "image/png", size: 5000, lastModified: stamp },
  y: { name: "y.pdf", type: "application/pdf", size: 5000, lastModified: stamp },
  z: pic("z.png", 50),
  w: pic("w.png", 11 * 1024 * 1024),
};
const TASKS = ["T1", "T2", "T3"];
const MESSAGES = ["boom", "decode failed", "", "the picture is larger than the canvas can hold"];

function chooseOp(r, world, open, counter) {
  const tags = Object.keys(POOL);
  const composer = world.run("selectedImages");
  const queued = [];
  for (const [tag, queue] of world.compressions) {
    queue.forEach((pending, nth) => queued.push({ tag, nth, left: !composer.includes(pending.item) }));
  }
  // A compression whose item a switch left behind is the one that exercises the copies.
  const left = queued.filter((entry) => entry.left);
  const guarded = new Set([...open.values()].filter((w) => w.of !== "composer").map((w) => w.of.task));
  const free = TASKS.filter((task) => !guarded.has(task));
  const parkedFull = Object.keys(world.sandbox.taskImages).filter((task) => world.sandbox.taskImages[task].length > 0);
  const tagOfName = (name) => tags.find((tag) => POOL[tag].name === name);
  const table = [
    [composer.length >= 7 ? 8 : 26, () => ADD(r.pick(tags))],
    [
      queued.length > 0 ? 30 : 0,
      () => {
        const { tag, nth } = left.length > 0 && r.chance(0.6) ? r.pick(left) : r.pick(queued);
        const roll = r.next();
        if (roll < 0.55) return OK(tag, half(POOL[tag].size), nth);
        if (roll < 0.7) return { ...SAME(tag), nth };
        return { ...FAIL(tag, r.pick(MESSAGES)), nth };
      },
    ],
    [
      composer.length > 0 ? 7 : 1,
      () =>
        composer.length > 0
          ? REMOVE(tagOfName(r.pick(composer).name), r.chance(0.3) ? "text" : undefined)
          : { op: "remove", id: "nope" },
    ],
    [2, () => ({ op: "clear" })],
    [free.length > 0 ? (queued.length > 0 ? 14 : 6) : 0, () => PARK(r.pick(free))],
    [queued.length > 0 ? 9 : 3, () => CLEAR_COMPOSER],
    [queued.length > 0 ? 12 : 6, () => RESTORE(r.pick(TASKS))],
    [free.length > 0 ? 2 : 0, () => ({ op: "drop_task", task: r.pick(free) })],
    [
      open.size < 2 ? 4 : 0,
      () => {
        counter.waits += 1;
        const name = `w${counter.waits}`;
        const task = parkedFull.length > 0 && r.chance(0.5) ? r.pick(parkedFull) : null;
        return WAIT(name, task === null ? "composer" : { task });
      },
    ],
    [open.size > 0 ? 6 : 0, () => WAIT_END(r.pick([...open.keys()]))],
    [open.size > 0 ? 2 : 0, () => TIMEOUT],
    [2, () => ({ op: "fail_next_create" })],
    [2, () => ({ op: "collect", task: r.pick(TASKS) })],
    [1, () => ({ op: "activate", task: r.pick(TASKS) })],
  ];
  const total = table.reduce((sum, [weight]) => sum + weight, 0);
  let roll = r.next() * total;
  for (const [weight, make] of table) {
    if (roll < weight) return make();
    roll -= weight;
  }
  return table[0][1]();
}

async function randomScript(seed, count) {
  const r = rng(seed);
  const world = makeWorld();
  const open = new Map();
  const counter = { waits: 0 };
  const steps = [];
  for (let index = 0; index < count; index += 1) {
    const raw = chooseOp(r, world, open, counter);
    const done = await step(world, POOL, raw);
    steps.push(done);
    if (raw.op === "wait_start") open.set(raw.name, raw);
    if (raw.op === "wait_end" && done.ret !== "pending") open.delete(raw.name);
  }
  scripts.push({ name: `random ${seed}`, files: enc(POOL), steps });
}

for (let seed = 1; seed <= 36; seed += 1) await randomScript(seed, 40);

writeVectors("ui_images_list", { recorded_by: "tools/golden/js/ui_images_list.mjs", node: process.version, scripts });
