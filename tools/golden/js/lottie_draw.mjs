// Records the canvas calls that lottie-web 5.12 makes, for `crates/aiia-ui-lottie/tests/vectors_draw.rs`.
//
// The recorder loads `static/js/lottie.min.js` into Node with the fake browser of `_lottie_env.mjs`,
// loads an animation, and writes the calls that reach the canvas after each step. The Rust player
// does the same steps on a recording canvas and must make the same calls in the same order.
//
// Cases:
//   - `sprout.json` in several canvas sizes, device pixel ratios and both palettes, every frame at
//     the first size. The file is in the repository.
//   - Small hand-made files (`_lottie_cases.mjs`) for the rules the real files do not reach.
//   - The five animations that the page adds (`checkmark`, `confetti`, `fireworks`, `shapes`,
//     `windows`), as one SHA-256 per frame. The files are not in this repository yet. They are read
//     from the main tree (`AIIA_MAIN_TREE`, default `../../ai-intervention-agent` next to the
//     worktrees). Without them the recorder keeps the digests that are already in the vector file.
//
// Steps, shared with the Rust test:
//   {"load": {"autoplay": false}}   load the animation (the options of `loadAnimation`)
//   {"goto": 12}                    `goToAndStop(12, true)`
//   {"resize": [w, h]}              change the container size and call `resize()`
//
// The dark palette is the page's own `_hourglassAnimationData(text, "dark")`, cut out of `app.js`.
//
// Run from the repository root:  node tools/golden/js/lottie_draw.mjs

import crypto from "node:crypto";
import fs from "node:fs";
import path from "node:path";
import vm from "node:vm";
import { PAGE_JS, REPO, VECTOR_DIR, writeVectors } from "./_util.mjs";
import { LOTTIE_DIR, loadLottie, mount } from "./_lottie_env.mjs";
import { cases } from "./_lottie_cases.mjs";

const NAME = "ui_lottie_draw";
const OWNER_FILES = ["checkmark", "confetti", "fireworks", "shapes", "windows"];
const MAIN_TREE = process.env.AIIA_MAIN_TREE ?? path.resolve(REPO, "..", "..", "ai-intervention-agent");
const OWNER_DIR = path.join(MAIN_TREE, "src", "ai_intervention_agent", "static", "lottie");

// ---- the page's own palette code ----

function extractFunction(source, name) {
  const start = source.indexOf(`function ${name}(`);
  if (start < 0) throw new Error(`app.js has no function ${name}`);
  let depth = 0;
  for (let i = source.indexOf("{", start); i < source.length; i += 1) {
    if (source[i] === "{") depth += 1;
    else if (source[i] === "}") {
      depth -= 1;
      if (depth === 0) return source.slice(start, i + 1);
    }
  }
  throw new Error(`unbalanced braces in ${name}`);
}

const appSource = fs.readFileSync(path.join(PAGE_JS, "app.js"), "utf8");
const paletteSource = ["_invertLottieRgb", "_invertLottieColors", "_hourglassAnimationData"]
  .map((name) => extractFunction(appSource, name))
  .join("\n");
const hourglassData = vm.runInNewContext(`${paletteSource}\n_hourglassAnimationData`);

// ---- running a case ----

/** Run the steps of a case in lottie-web and return the calls after each step. */
function run(animationText, palette, size, dpr, steps) {
  const data = hourglassData(animationText, palette);
  const { lottie, env } = loadLottie({ width: size[0], height: size[1], dpr });
  const out = [];
  let mounted = null;
  let seen = 0;
  const flush = () => {
    const log = mounted.log;
    out.push(log.slice(seen));
    seen = log.length;
  };
  for (const step of steps) {
    if ("load" in step) {
      mounted = mount(lottie, env, data, step.load);
      flush();
    } else if ("goto" in step) {
      mounted.item.goToAndStop(step.goto, true);
      flush();
    } else if ("resize" in step) {
      env.size.width = step.resize[0];
      env.size.height = step.resize[1];
      mounted.item.resize();
      flush();
    } else {
      throw new Error(`unknown step ${JSON.stringify(step)}`);
    }
  }
  return out;
}

/**
 * A SHA-256 over the calls. A number goes in as the 8 bytes of its double, so that no rule for
 * printing numbers is involved, and a minus zero counts as zero because JSON has no minus zero.
 * A string goes in as its JSON text. The Rust test builds the same bytes.
 */
function digest(calls) {
  const hash = crypto.createHash("sha256");
  const bits = Buffer.alloc(8);
  for (const entry of calls) {
    for (const part of entry) {
      if (typeof part === "number" && Number.isFinite(part)) {
        bits.writeDoubleBE(part === 0 ? 0 : part);
        hash.update("n");
        hash.update(bits);
      } else {
        hash.update("s");
        hash.update(`${JSON.stringify(typeof part === "number" ? null : part)}\n`);
      }
    }
    hash.update(";");
  }
  return hash.digest("hex");
}

const sha256 = (buffer) => crypto.createHash("sha256").update(buffer).digest("hex");
const frames = (count) => Array.from({ length: count }, (_, i) => i);

// ---- the cases ----

const draw = [];
function add(name, source, palette, size, dpr, steps) {
  const text = JSON.stringify("file" in source ? JSON.parse(fs.readFileSync(path.join(LOTTIE_DIR, source.file), "utf8")) : source.animation);
  const out = run(text, palette, size, dpr, steps);
  draw.push({ name, source, palette, size, dpr, steps, out });
}

const load = { load: { autoplay: false } };
const goto = (list) => list.map((frame) => ({ goto: frame }));

// sprout.json: 72 frames of 12 fps, 1200 by 1200.
add("sprout 400x400", { file: "sprout.json" }, "light", [400, 400], 1, [
  load,
  ...goto(frames(72)),
  ...goto([0.5, 35.25, 35.75]),
  { resize: [200, 100] },
  ...goto([6, 7]),
  { resize: [100, 100] },
  ...goto([8, 9]),
]);
add("sprout wide", { file: "sprout.json" }, "light", [64, 32], 1, [load, ...goto([0, 17, 36, 71, 3])]);
add("sprout tall dpr 2", { file: "sprout.json" }, "light", [32, 64], 2, [load, ...goto([0, 18, 55, 71])]);
add("sprout dark dpr 1.5", { file: "sprout.json" }, "dark", [100, 100], 1.5, [load, ...goto([0, 10, 30, 71])]);
add("sprout dark 400x400", { file: "sprout.json" }, "dark", [400, 400], 1, [load, ...goto([0, 1, 2, 24, 48])]);

for (const item of cases()) {
  add(item.name, { animation: item.animation }, "light", [100, 100], 1, [load, ...goto(item.frames)]);
  add(`${item.name} wide dpr 2`, { animation: item.animation }, "light", [150, 100], 2, [load, ...goto(item.frames.filter((_, i) => i % 2 === 0))]);
  add(`${item.name} tall dpr 1.5`, { animation: item.animation }, "light", [60, 90], 1.5, [load, ...goto(item.frames.filter((_, i) => i % 3 === 0))]);
}
for (const name of ["colours", "nested", "transforms", "precompositions"]) {
  const item = cases().find((entry) => entry.name === name);
  add(`${name} dark`, { animation: item.animation }, "dark", [100, 100], 1, [load, ...goto(item.frames)]);
}

// ---- the five files of the page that are not in this repository ----

function ownerCases(name, text) {
  const total = Math.floor(JSON.parse(text).op - JSON.parse(text).ip);
  const configs = [
    ["light", [400, 400], 1, frames(total)],
    ["dark", [400, 400], 1, [0, 1, Math.floor(total / 2), total - 1]],
    ["light", [96, 64], 2, [0, Math.floor(total / 3), total - 1]],
    ["dark", [64, 96], 1.5, [0, Math.floor(total / 2)]],
  ];
  return configs.map(([palette, size, dpr, list]) => {
    const steps = [load, ...goto(list)];
    const out = run(text, palette, size, dpr, steps);
    return {
      palette,
      size,
      dpr,
      steps,
      calls: out.map((calls) => calls.length),
      digests: out.map(digest),
    };
  });
}

let owner = [];
const missing = OWNER_FILES.filter((name) => !fs.existsSync(path.join(OWNER_DIR, `${name}.json`)));
if (missing.length === 0) {
  for (const name of OWNER_FILES) {
    const buffer = fs.readFileSync(path.join(OWNER_DIR, `${name}.json`));
    owner.push({ file: `${name}.json`, sha256: sha256(buffer), cases: ownerCases(name, buffer.toString("utf8")) });
  }
} else {
  const previous = ["json", "json.gz"].map((ext) => path.join(VECTOR_DIR, `${NAME}.${ext}`)).find((file) => fs.existsSync(file));
  console.error(`not found in ${OWNER_DIR}: ${missing.join(", ")}`);
  if (previous) {
    const raw = fs.readFileSync(previous);
    const text = previous.endsWith(".gz") ? (await import("node:zlib")).gunzipSync(raw).toString("utf8") : raw.toString("utf8");
    owner = JSON.parse(text).owner ?? [];
    console.error(`kept the ${owner.length} owner file digests of the vector file that is there`);
  }
}

writeVectors(NAME, {
  note: "Canvas calls of lottie-web 5.12 per step. `draw[].out[i]` is the list of calls after `steps[i]`. `owner` has one SHA-256 per step for files the page adds.",
  draw,
  owner,
});
