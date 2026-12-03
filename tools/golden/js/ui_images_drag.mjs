// Records the drop of files on the page: `initializeDragAndDrop` of `image-upload.js`.
//
//     node tools/golden/js/ui_images_drag.mjs
//
// Writes contract/vectors/ui_images_drag.json(.gz). Replayed by
// crates/aiia-ui-core/tests/vectors_ui_images_drag.rs.
//
// The recorder runs the real script in a Node `vm` context against a small recording page: the
// answer box and the overlay with the classes that the page puts on them, a document that keeps
// its listeners by type and calls them in the order they were added, a clock that the script
// moves by hand, and the frame queue of the browser that the script runs one frame at a time.
// Every call that the page makes on the clock, on a frame or on an event goes into a log in the
// order it happens. After each step the recorder writes the time, the timers that wait and the
// classes of the two elements.
//
// A step is an event (`dragenter`, `dragover`, `dragleave`, `drop`) with the types and the files
// that its data holds, a move of the clock, one frame, a change of the number of pictures in the
// strip, or the end of an upload. An upload that ends tells the page which of its files were
// refused and why, the way `handleFileUpload` leaves the reasons it keeps.

import { enc, rng, writeVectors } from "./_ui.mjs";
import { loadScripts, say, settle, UPLOAD, VALIDATION } from "./_images.mjs";

function makeWorld() {
  const log = [];
  const state = { now: 0, timerSeq: 1, order: 0, frameSeq: 1 };
  const timers = new Map();
  const frames = [];
  const uploads = [];

  const classList = (name, set) => ({
    add: (value) => {
      log.push(["class", name, "add", value]);
      set.add(value);
    },
    remove: (value) => {
      log.push(["class", name, "remove", value]);
      set.delete(value);
    },
    contains: (value) => set.has(value),
  });
  const textareaClasses = new Set();
  const overlayClasses = new Set(["hidden"]);
  const textarea = { classList: classList("textarea", textareaClasses) };
  const overlay = { classList: classList("overlay", overlayClasses) };

  const listeners = [];
  const doc = {
    readyState: "complete",
    getElementById: (id) => (id === "feedback-text" ? textarea : id === "drag-overlay" ? overlay : null),
    addEventListener: (type, handler, options) => {
      if (!["dragenter", "dragover", "dragleave", "drop"].includes(type)) return;
      const passive = options && options.passive === false ? "passive:false" : "default";
      log.push(["listen", type, handler.name, passive]);
      listeners.push({ type, handler });
    },
    removeEventListener: (type, handler) => {
      const at = listeners.findIndex((entry) => entry.type === type && entry.handler === handler);
      if (at >= 0) listeners.splice(at, 1);
    },
  };

  const sandbox = {
    console: { debug() {}, log() {}, warn() {}, error() {} },
    performance: { now: () => state.now },
    Date: { now: () => 1_700_000_000_000 + state.now },
    t: say,
    showStatus: (message, level) => log.push(["status", message, level]),
    AIIA_I18N: { t: say },
    module: { exports: {} },
    taskImages: {},
    document: doc,
    addEventListener: () => {},
    setInterval: () => 0,
    clearInterval: () => {},
    setTimeout: (fn, ms) => {
      const id = state.timerSeq++;
      state.order += 1;
      timers.set(id, { id, due: state.now + (ms ?? 0), order: state.order, fn });
      log.push(["setTimeout", id, ms ?? 0]);
      return id;
    },
    clearTimeout: (id) => {
      log.push(["clearTimeout", id ?? null]);
      timers.delete(id);
    },
    requestAnimationFrame: (fn) => {
      frames.push(fn);
      log.push(["requestAnimationFrame"]);
      return state.frameSeq++;
    },
    __upload: (files) => {
      log.push(["upload", files.map((file) => file.name)]);
      return new Promise((resolve) => uploads.push({ files, resolve }));
    },
  };
  const { run } = loadScripts(sandbox, [VALIDATION, UPLOAD]);
  // The script declares its own `handleFileUpload`, and a declaration replaces what the context
  // had under that name. The stub goes in after the load, so that a drop calls the stub and the
  // vectors hold the drop alone, not the upload that the other recorders cover.
  run("handleFileUpload = __upload");
  const started = run("initializeDragAndDrop()");
  return { log, state, timers, frames, uploads, listeners, textareaClasses, overlayClasses, sandbox, run, started };
}

// Calls the listeners of the type in the order they were added, as the browser does.
function dispatch(world, type, event) {
  for (const entry of [...world.listeners]) {
    if (entry.type === type) entry.handler(event);
  }
}

function makeEvent(world, op) {
  const dataTransfer =
    op.types === undefined
      ? undefined
      : {
          types: op.types,
          files: (op.files ?? []).map((name) => ({ name })),
          set dropEffect(value) {
            world.log.push(["dropEffect", value]);
          },
        };
  return {
    type: op.op,
    dataTransfer,
    preventDefault: () => world.log.push(["preventDefault"]),
    stopPropagation: () => world.log.push(["stopPropagation"]),
  };
}

async function perform(world, op) {
  const { state, timers, frames } = world;
  switch (op.op) {
    case "dragenter":
    case "dragover":
    case "dragleave":
    case "drop":
      dispatch(world, op.op, makeEvent(world, op));
      break;
    case "advance": {
      const target = state.now + op.ms;
      for (;;) {
        const due = [...timers.values()].filter((timer) => timer.due <= target);
        if (due.length === 0) break;
        due.sort((a, b) => a.due - b.due || a.order - b.order);
        const next = due[0];
        timers.delete(next.id);
        state.now = Math.max(state.now, next.due);
        world.log.push(["timer", next.id]);
        next.fn();
      }
      state.now = target;
      break;
    }
    case "frame": {
      const batch = frames.splice(0);
      world.log.push(["frame", batch.length]);
      for (const callback of batch) callback(state.now);
      break;
    }
    case "strip":
      world.run(`selectedImages = new Array(${op.count}).fill(null).map((_, i) => ({ id: i }))`);
      break;
    case "upload_done": {
      const upload = world.uploads.shift();
      if (!upload) break;
      upload.files.forEach((file, index) => {
        const reason = (op.reasons ?? [])[index];
        if (typeof reason === "string") world.sandbox.__reasons.set(file, reason);
      });
      upload.resolve();
      await settle();
      break;
    }
    default:
      throw new Error(`unknown op ${op.op}`);
  }
  await settle();
}

function stateOf(world) {
  return {
    now: world.state.now,
    timers: [...world.timers.values()].sort((a, b) => a.due - b.due || a.order - b.order).map((timer) => [timer.id, timer.due]),
    frames: world.frames.length,
    overlay: [...world.overlayClasses].sort(),
    textarea: [...world.textareaClasses].sort(),
    uploads: world.uploads.length,
  };
}

const scripts = [];
async function script(name, ops) {
  const world = makeWorld();
  // The page keeps the reason that it kept for each file in a weak map of its own. The recorder
  // reaches it through a name of the context, and the replay learns the reasons from the step.
  world.sandbox.__reasons = world.run("_failureReasonByFile");
  const start = { log: [...world.log], started: world.started, state: stateOf(world) };
  const steps = [];
  for (const op of ops) {
    world.log.length = 0;
    await perform(world, op);
    steps.push({ op, effects: [...world.log], after: stateOf(world) });
  }
  scripts.push({ name, start, steps });
}

const FILES = ["Files"];
const TEXT = ["text/plain"];
const both = ["text/plain", "Files"];
const enter = (types = FILES) => ({ op: "dragenter", types });
const over = (types = FILES) => ({ op: "dragover", types });
const leave = (types = FILES) => ({ op: "dragleave", types });
const drop = (files = ["a.png"], types = FILES) => ({ op: "drop", types, files });
const advance = (ms) => ({ op: "advance", ms });
const frame = { op: "frame" };

await script("a drag over the page shows the overlay", [enter(), frame]);
await script("a drag of text does nothing", [enter(TEXT), over(TEXT), leave(TEXT), drop([], TEXT), advance(500), frame]);
await script("a drag with text and files counts as files", [enter(both), frame]);
await script("an event without data does nothing", [{ op: "dragenter" }, { op: "dragover" }, { op: "dragleave" }, { op: "drop" }]);
await script("an event with empty types does nothing", [enter([]), drop([], [])]);
await script("leaving hides the overlay after a pause", [enter(), frame, advance(100), leave(), advance(99), frame, advance(1), frame]);
await script("a second enter within the throttle is lost", [enter(), advance(50), enter(), advance(60), leave(), advance(100), frame]);
await script("two enters after the throttle both count", [enter(), advance(100), enter(), advance(100), leave(), advance(200), frame, leave(), advance(200), frame]);
await script("two leaves within the throttle count once", [enter(), advance(100), enter(), advance(60), leave(), advance(10), leave(), advance(200), frame]);
await script("a leave after a lost enter hides at once", [enter(), enter(), advance(100), leave(), advance(100), frame]);
await script("a leave without an enter", [leave(), advance(100), frame]);
await script("an enter during the pause does not cancel the hide", [enter(), advance(100), leave(), advance(50), enter(), advance(60), frame]);
await script("a new leave replaces the timer of the old one", [enter(), advance(100), enter(), advance(100), leave(), advance(60), leave(), advance(100), frame]);
await script("over sets the drop effect once in fifty milliseconds", [over(), over(), advance(49), over(), advance(1), over()]);
await script("the three throttles are separate", [enter(), over(), leave(), advance(50), enter(), over(), leave()]);
await script("a drop hides the overlay and clears the timer", [enter(), advance(100), leave(), drop(["a.png"]), frame, advance(300), frame]);
await script("a drop without files", [enter(), drop([]), frame]);
await script("a drop of one file uploads it", [enter(), drop(["a.png"]), frame, { op: "upload_done" }]);
await script("a drop of three files uploads them in order", [drop(["a.png", "b.png", "c.png"]), { op: "upload_done" }]);
await script("a drop on a full strip says so and uploads nothing", [{ op: "strip", count: 10 }, drop(["a.png"]), { op: "upload_done" }]);
await script("a drop on a strip over the limit", [{ op: "strip", count: 12 }, drop(["a.png"])]);
await script("a drop on a strip of nine uploads", [{ op: "strip", count: 9 }, drop(["a.png", "b.png"]), { op: "upload_done" }]);
await script("a refused file for the limit says it once more", [
  drop(["a.png", "b.png", "c.png"]),
  { op: "upload_done", reasons: [null, "status.maxImages{count=10}", "status.maxImages{count=10}"] },
]);
await script("a file refused for another reason does not", [
  drop(["a.pdf", "b.png"]),
  { op: "upload_done", reasons: ["validation.unsupportedFormat{type=application/pdf}", null] },
]);
await script("the first file with the limit reason decides", [
  drop(["a.png", "b.png"]),
  { op: "upload_done", reasons: ["other", "status.maxImages{count=10}"] },
]);
await script("a reason that only looks like the limit", [
  drop(["a.png"]),
  { op: "upload_done", reasons: ["status.maxImages{count=9}"] },
]);
await script("two drops in a row", [drop(["a.png"]), drop(["b.png"]), { op: "upload_done", reasons: ["status.maxImages{count=10}"] }, { op: "upload_done" }]);
await script("a drop after a full strip emptied", [{ op: "strip", count: 10 }, drop(["a.png"]), { op: "strip", count: 0 }, drop(["b.png"]), { op: "upload_done" }]);
await script("a drop of both text and files", [drop(["a.png"], both), { op: "upload_done" }]);
await script("a drop of text only is ignored", [enter(), drop([], TEXT), frame]);
await script("frames run in the order of the requests", [enter(), advance(100), leave(), advance(100), enter(), frame, advance(100), frame]);
await script("a frame with nothing waiting", [frame, frame]);
await script("a long idle after a drag", [enter(), advance(100), leave(), advance(5000), frame, frame]);

// Random scripts.
const r = rng(20260305);
const TYPE_SETS = [FILES, FILES, FILES, TEXT, both, [], undefined];
const FILE_NAMES = ["a.png", "b.jpg", "c.gif", "d.pdf", "e.webp"];
const MS = [0, 1, 10, 30, 49, 50, 51, 60, 99, 100, 101, 150, 250, 1000];
function chooseOp() {
  const roll = r.int(0, 99);
  const types = r.pick(TYPE_SETS);
  if (roll < 22) return types === undefined ? { op: "dragenter" } : enter(types);
  if (roll < 40) return types === undefined ? { op: "dragleave" } : leave(types);
  if (roll < 50) return types === undefined ? { op: "dragover" } : over(types);
  if (roll < 60) {
    const count = r.int(0, 4);
    return types === undefined ? { op: "drop" } : { op: "drop", types, files: FILE_NAMES.slice(0, count) };
  }
  if (roll < 80) return advance(r.pick(MS));
  if (roll < 90) return frame;
  if (roll < 94) return { op: "strip", count: r.pick([0, 3, 8, 9, 10, 11]) };
  const reasons = Array.from({ length: 4 }, () => r.pick([null, null, "status.maxImages{count=10}", "other reason"]));
  return { op: "upload_done", reasons };
}
for (let seed = 0; seed < 48; seed += 1) {
  const ops = [];
  for (let index = 0; index < 40; index += 1) ops.push(chooseOp());
  await script(`random ${seed}`, ops);
}

writeVectors("ui_images_drag", { recorded_by: "tools/golden/js/ui_images_drag.mjs", scripts: enc(scripts) });
