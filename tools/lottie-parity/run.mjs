// Pixel parity of the Rust Lottie player against lottie-web, in real browsers.
//
// The tool builds `tools/lottie-parity/probe` for `wasm32-unknown-unknown`, serves a test page, and
// opens it in Chromium and WebKit. The page draws every frame of an animation twice, once with
// `static/js/lottie.min.js` and once with the Rust player, on canvases of the same size, and counts
// the pixels that differ. A pixel counts when any channel differs by more than 48. The pass mark is
// at most 0.1 percent of the pixels of any single frame (`docs/rust-rewrite/frontend/parity-checklist.md`
// section 1, "Shot").
//
// It also mounts the player that the page ships (`WebPlayer`) and plays the events of the page at
// it: blur, interaction, a theme change and the drop. That covers the browser glue that the build
// machine cannot run.
//
// Run it from the repository root:
//
//     node tools/lottie-parity/run.mjs
//     node tools/lottie-parity/run.mjs --browsers webkit --files sprout --sample 12
//
// Options:
//     --browsers a,b      chromium and webkit (default both)
//     --files a,b         sprout and the five owner animations (default all that can be read)
//     --sizes WxH,WxH     container sizes in CSS pixels (default 300x300,280x200,200x400,96x64,600x600)
//     --dprs 1,2          device pixel ratios (default 1,2)
//     --palettes a,b      light and dark (default both)
//     --sample N          draw N evenly spread frames instead of every frame
//     --no-build          reuse the build of the last run
//     --no-smoke          skip the mounted player
//     --exact             fail when any pixel differs at all. The player makes the calls that lottie-web
//                         makes, so a full run is exact, and this catches a drift the pass mark lets by
//     --install-browsers  download the browsers into the work folder when none is found
//     --out FILE          the JSON report (default <work folder>/report.json)
//
// Environment:
//     AIIA_PARITY_DIR     work folder, default /private/tmp/aiia-lottie-parity. Playwright, the
//                         build and the report live there. Nothing is installed in the repository.
//     AIIA_PW_DIR         where `playwright-core` is installed, default <work folder>/pw
//     AIIA_CHROMIUM       path of a Chromium headless shell
//     AIIA_WEBKIT         path of the Playwright WebKit launcher (`pw_run.sh`)
//     AIIA_MAIN_TREE      the checkout that holds the five owner animations, default
//                         ../../ai-intervention-agent. They are read from there and never copied.
//     CARGO_TARGET_DIR    where cargo builds
//
// The exit code is 1 when a frame is over the pass mark and 2 when the run could not finish.

import { spawnSync } from "node:child_process";
import fs from "node:fs";
import http from "node:http";
import { createRequire } from "node:module";
import os from "node:os";
import path from "node:path";
import { fileURLToPath } from "node:url";

const HERE = path.dirname(fileURLToPath(import.meta.url));
const REPO = path.resolve(HERE, "..", "..");
const STATIC = path.join(REPO, "src", "ai_intervention_agent", "static");
const MAIN_TREE = process.env.AIIA_MAIN_TREE ?? path.resolve(REPO, "..", "..", "ai-intervention-agent");
const OWNER_DIR = path.join(MAIN_TREE, "src", "ai_intervention_agent", "static", "lottie");
const WORK = process.env.AIIA_PARITY_DIR ?? "/private/tmp/aiia-lottie-parity";
const PW_DIR = process.env.AIIA_PW_DIR ?? path.join(WORK, "pw");
const PW_VERSION = "1.61.1";
const PKG = path.join(WORK, "pkg");

const THRESHOLD = 48;
const LIMIT_PERCENT = 0.1;
const OWNER_FILES = ["checkmark", "confetti", "fireworks", "shapes", "windows"];
const DEFAULT_SIZES = ["300x300", "280x200", "200x400", "96x64", "600x600"];

// ---- options ----

function parseArgs(argv) {
  const options = {
    browsers: ["chromium", "webkit"],
    files: null,
    sizes: DEFAULT_SIZES,
    dprs: [1, 2],
    palettes: ["light", "dark"],
    sample: 0,
    build: true,
    smoke: true,
    exact: false,
    installBrowsers: false,
    out: path.join(WORK, "report.json"),
  };
  const list = (value) => value.split(",").filter(Boolean);
  for (let i = 0; i < argv.length; i += 1) {
    const flag = argv[i];
    const value = () => {
      i += 1;
      if (i >= argv.length) throw new Error(`${flag} needs a value`);
      return argv[i];
    };
    if (flag === "--browsers") options.browsers = list(value());
    else if (flag === "--files") options.files = list(value());
    else if (flag === "--sizes") options.sizes = list(value());
    else if (flag === "--dprs") options.dprs = list(value()).map(Number);
    else if (flag === "--palettes") options.palettes = list(value());
    else if (flag === "--sample") options.sample = Number(value());
    else if (flag === "--out") options.out = value();
    else if (flag === "--no-build") options.build = false;
    else if (flag === "--no-smoke") options.smoke = false;
    else if (flag === "--exact") options.exact = true;
    else if (flag === "--install-browsers") options.installBrowsers = true;
    else throw new Error(`unknown option ${flag}`);
  }
  for (const browser of options.browsers) {
    if (!["chromium", "webkit"].includes(browser)) throw new Error(`unknown browser ${browser}`);
  }
  for (const palette of options.palettes) {
    if (!["light", "dark"].includes(palette)) throw new Error(`unknown palette ${palette}`);
  }
  return options;
}

// ---- helpers ----

function run(command, args, options = {}) {
  const result = spawnSync(command, args, { cwd: REPO, encoding: "utf8", stdio: ["ignore", "pipe", "inherit"], ...options });
  if (result.error) throw new Error(`${command}: ${result.error.message}`);
  if (result.status !== 0) throw new Error(`${command} ${args.join(" ")} exited with ${result.status}`);
  return result.stdout ?? "";
}

function fileSize(file) {
  return fs.statSync(file).size;
}

function brotliSize(file) {
  const out = path.join(WORK, "size.br");
  run("brotli", ["-q", "11", "-f", "-o", out, file]);
  return fileSize(out);
}

// `_hourglassAnimationData` and the two functions it uses, cut out of `app.js`. The page that
// draws with lottie-web uses the code of the real page for the dark palette.
function paletteScript() {
  const source = fs.readFileSync(path.join(STATIC, "js", "app.js"), "utf8");
  const cut = (name) => {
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
  };
  return ["_invertLottieRgb", "_invertLottieColors", "_hourglassAnimationData"].map(cut).join("\n");
}

// ---- the animations ----

function animationFiles(requested) {
  const found = new Map();
  const add = (name, file) => {
    if (fs.existsSync(file)) found.set(name, file);
  };
  add("sprout", path.join(STATIC, "lottie", "sprout.json"));
  for (const name of OWNER_FILES) add(name, path.join(OWNER_DIR, `${name}.json`));
  const wanted = requested ?? [...found.keys()];
  const files = new Map();
  for (const name of wanted) {
    if (!found.has(name)) {
      console.error(`skipped ${name}: the file is not there (${OWNER_FILES.includes(name) ? OWNER_DIR : "static/lottie"})`);
      continue;
    }
    files.set(name, found.get(name));
  }
  if (files.size === 0) throw new Error("there is no animation to compare");
  return files;
}

// ---- the build ----

// The build keeps the `target_features` section (`strip = "none"`), so that wasm-bindgen and
// wasm-opt know which WebAssembly features the code uses. `wasm-opt -Oz` then drops the names.
function build() {
  const target = process.env.CARGO_TARGET_DIR ?? path.join(REPO, "target");
  run("cargo", ["build", "-p", "aiia-lottie-probe", "--target", "wasm32-unknown-unknown", "--profile", "release-wasm"], {
    stdio: ["ignore", "inherit", "inherit"],
    env: { ...process.env, CARGO_PROFILE_RELEASE_WASM_STRIP: "none" },
  });
  const raw = path.join(target, "wasm32-unknown-unknown", "release-wasm", "aiia_lottie_probe.wasm");
  fs.rmSync(PKG, { recursive: true, force: true });
  fs.mkdirSync(PKG, { recursive: true });
  run("wasm-bindgen", ["--target", "web", "--no-typescript", "--remove-name-section", "--remove-producers-section", "--out-dir", PKG, raw]);
  const wasm = path.join(PKG, "aiia_lottie_probe_bg.wasm");
  const glue = path.join(PKG, "aiia_lottie_probe.js");
  const sizes = { cargo: fileSize(raw), bindgen: fileSize(wasm) };
  run("wasm-opt", ["-Oz", "-o", wasm, wasm]);
  sizes.optimized = fileSize(wasm);
  sizes.brotli = brotliSize(wasm);
  sizes.glue = fileSize(glue);
  sizes.glueBrotli = brotliSize(glue);
  fs.writeFileSync(path.join(WORK, "sizes.json"), `${JSON.stringify(sizes)}\n`);
  return sizes;
}

function readSizes() {
  return JSON.parse(fs.readFileSync(path.join(WORK, "sizes.json"), "utf8"));
}

// ---- Playwright ----

function loadPlaywright() {
  if (!fs.existsSync(path.join(PW_DIR, "node_modules", "playwright-core"))) {
    fs.mkdirSync(PW_DIR, { recursive: true });
    fs.writeFileSync(path.join(PW_DIR, "package.json"), '{"name":"aiia-lottie-parity-pw","private":true}\n');
    console.error(`installing playwright-core@${PW_VERSION} in ${PW_DIR}`);
    run("npm", ["install", "--no-audit", "--no-fund", "--prefer-offline", `playwright-core@${PW_VERSION}`], { cwd: PW_DIR, stdio: ["ignore", "inherit", "inherit"] });
  }
  return createRequire(path.join(PW_DIR, "index.js"))("playwright-core");
}

function browserRoots() {
  const roots = [];
  if (process.env.PLAYWRIGHT_BROWSERS_PATH) roots.push(process.env.PLAYWRIGHT_BROWSERS_PATH);
  roots.push(path.join(WORK, "browsers"));
  roots.push(
    process.platform === "darwin"
      ? path.join(os.homedir(), "Library", "Caches", "ms-playwright")
      : path.join(os.homedir(), ".cache", "ms-playwright"),
  );
  return roots;
}

// The newest revision of a browser in the folders where Playwright keeps them.
function cachedBrowser(prefix, relatives) {
  for (const root of browserRoots()) {
    if (!fs.existsSync(root)) continue;
    const revisions = fs
      .readdirSync(root)
      .filter((name) => name.startsWith(`${prefix}-`))
      .map((name) => ({ name, revision: Number(name.slice(prefix.length + 1)) }))
      .filter((entry) => Number.isFinite(entry.revision))
      .sort((a, b) => b.revision - a.revision);
    for (const { name } of revisions) {
      for (const relative of relatives) {
        const candidate = path.join(root, name, ...relative);
        if (fs.existsSync(candidate)) return candidate;
      }
    }
  }
  return null;
}

function findExecutable(kind, installBrowsers) {
  const fromEnvironment = process.env[kind === "chromium" ? "AIIA_CHROMIUM" : "AIIA_WEBKIT"];
  if (fromEnvironment) return fromEnvironment;
  const look = () =>
    kind === "chromium"
      ? cachedBrowser("chromium_headless_shell", [
          ["chrome-headless-shell-mac-arm64", "chrome-headless-shell"],
          ["chrome-headless-shell-mac-x64", "chrome-headless-shell"],
          ["chrome-headless-shell-linux64", "chrome-headless-shell"],
        ])
      : cachedBrowser("webkit", [["pw_run.sh"]]);
  let found = look();
  if (!found && installBrowsers) {
    const browsers = path.join(WORK, "browsers");
    console.error(`installing ${kind} in ${browsers}`);
    const cli = path.join(PW_DIR, "node_modules", "playwright-core", "cli.js");
    run("node", [cli, "install", kind === "chromium" ? "chromium-headless-shell" : "webkit"], {
      stdio: ["ignore", "inherit", "inherit"],
      env: { ...process.env, PLAYWRIGHT_BROWSERS_PATH: browsers },
    });
    found = look();
  }
  if (!found) {
    throw new Error(`no ${kind} found. Set AIIA_${kind === "chromium" ? "CHROMIUM" : "WEBKIT"}, or run again with --install-browsers`);
  }
  return found;
}

// ---- the server ----

function serve(files) {
  const page = fs.readFileSync(path.join(HERE, "page.html"));
  const lottie = fs.readFileSync(path.join(STATIC, "js", "lottie.min.js"));
  const palette = Buffer.from(paletteScript());
  const types = { ".js": "text/javascript", ".wasm": "application/wasm", ".json": "application/json" };
  const server = http.createServer((request, response) => {
    const url = new URL(request.url, "http://localhost");
    const send = (body, type) => {
      response.writeHead(200, { "content-type": type, "cache-control": "no-store" });
      response.end(body);
    };
    const missing = () => {
      response.writeHead(404);
      response.end("not found");
    };
    const route = decodeURIComponent(url.pathname);
    if (route === "/") return send(page, "text/html; charset=utf-8");
    if (route === "/lottie.min.js") return send(lottie, types[".js"]);
    if (route === "/app-palette.js") return send(palette, types[".js"]);
    if (route.startsWith("/anim/")) {
      const file = files.get(path.basename(route, ".json"));
      return file ? send(fs.readFileSync(file), types[".json"]) : missing();
    }
    if (route.startsWith("/pkg/")) {
      const file = path.join(PKG, path.basename(route));
      return fs.existsSync(file) ? send(fs.readFileSync(file), types[path.extname(file)] ?? "application/octet-stream") : missing();
    }
    return missing();
  });
  return new Promise((resolve) => {
    server.listen(0, "127.0.0.1", () => resolve({ server, port: server.address().port }));
  });
}

// ---- the comparison ----

function percent(part, whole) {
  return whole === 0 ? 0 : (part / whole) * 100;
}

function row(browser, name, palette, size, dpr, result) {
  const worst = result.worst;
  return {
    browser,
    file: name,
    palette,
    size,
    dpr,
    frames: result.frames,
    canvas: result.canvas.join("x"),
    pixels: result.pixels,
    over: result.over,
    percent: percent(result.over, result.pixels),
    worstPercent: percent(worst.over, worst.pixels),
    worstFrame: worst.frame,
    max: result.max,
    mean: result.sum / (result.pixels * 4),
    differing: result.differing,
    drawn: result.drawn,
  };
}

async function compareBrowser(playwright, kind, executable, options, files, report) {
  const browser = await playwright[kind].launch({ headless: true, executablePath: executable, timeout: 60000 });
  console.error(`${kind} ${browser.version()}`);
  const problems = [];
  try {
    for (const dpr of options.dprs) {
      const context = await browser.newContext({ viewport: { width: 800, height: 800 }, deviceScaleFactor: dpr });
      const page = await context.newPage();
      page.on("pageerror", (error) => problems.push(`${kind} dpr ${dpr}: page error: ${error.message}`));
      page.on("console", (message) => {
        if (message.type() === "error") problems.push(`${kind} dpr ${dpr}: console: ${message.text()}`);
      });
      await page.goto(`http://127.0.0.1:${report.port}/`, { waitUntil: "load" });
      await page.evaluate(() => window.parity.ready);
      const seen = await page.evaluate(() => window.devicePixelRatio);
      if (seen !== dpr) throw new Error(`${kind} reports a device pixel ratio of ${seen}, not ${dpr}`);
      for (const [name] of files) {
        for (const palette of options.palettes) {
          for (const size of options.sizes) {
            const [width, height] = size.split("x").map(Number);
            const result = await page.evaluate((arguments_) => window.parity.compare(arguments_), {
              name,
              dark: palette === "dark",
              width,
              height,
              sample: options.sample,
              threshold: THRESHOLD,
            });
            if (result.error) {
              problems.push(`${kind} ${name} ${palette} ${size} dpr ${dpr}: ${result.error}`);
              continue;
            }
            if (result.drawn === 0) {
              problems.push(`${kind} ${name} ${palette} ${size} dpr ${dpr}: lottie-web drew nothing, so equal canvases prove nothing`);
              continue;
            }
            report.rows.push(row(kind, name, palette, size, dpr, result));
          }
        }
      }
      if (options.smoke && dpr === options.dprs[0]) {
        const text = await page.evaluate(() => fetch("/anim/sprout.json").then((response) => response.text()));
        report.smoke[kind] = await page.evaluate((animation) => window.parity.smoke(animation), text);
      }
      await context.close();
    }
  } finally {
    await browser.close();
  }
  return problems;
}

// ---- the report ----

function pad(value, width, right = false) {
  const text = String(value);
  return right ? text.padStart(width) : text.padEnd(width);
}

function printRows(rows) {
  console.log(
    [
      pad("browser", 8), pad("file", 10), pad("palette", 7), pad("size", 8), pad("dpr", 3),
      pad("frames", 6, true), pad("drawn px", 9, true), pad("pixels over 48", 14, true),
      pad("percent", 8, true), pad("worst frame %", 13, true), pad("max", 4, true),
      pad("mean diff", 10, true),
    ].join("  "),
  );
  for (const r of rows) {
    console.log(
      [
        pad(r.browser, 8), pad(r.file, 10), pad(r.palette, 7), pad(r.size, 8), pad(r.dpr, 3),
        pad(r.frames, 6, true), pad(Math.round(r.drawn / r.frames), 9, true), pad(r.over, 14, true),
        pad(r.percent.toFixed(4), 8, true), pad(`${r.worstPercent.toFixed(4)} (${r.worstFrame})`, 13, true),
        pad(r.max, 4, true), pad(r.mean.toFixed(5), 10, true),
      ].join("  "),
    );
  }
}

function summarize(rows, key) {
  const groups = new Map();
  for (const r of rows) {
    const name = key(r);
    const group = groups.get(name) ?? { rows: 0, frames: 0, pixels: 0, over: 0, sum: 0, worst: 0, max: 0 };
    group.rows += 1;
    group.frames += r.frames;
    group.pixels += r.pixels;
    group.over += r.over;
    group.sum += r.mean * r.pixels * 4;
    group.worst = Math.max(group.worst, r.worstPercent);
    group.max = Math.max(group.max, r.max);
    groups.set(name, group);
  }
  return groups;
}

function printSummary(title, groups) {
  console.log(`\n${title}`);
  console.log([pad("", 18), pad("configs", 7, true), pad("frames", 7, true), pad("over 48", 9, true), pad("percent", 8, true), pad("worst frame %", 13, true), pad("max", 4, true), pad("mean diff", 10, true)].join("  "));
  for (const [name, g] of groups) {
    console.log(
      [
        pad(name, 18), pad(g.rows, 7, true), pad(g.frames, 7, true), pad(g.over, 9, true),
        pad(percent(g.over, g.pixels).toFixed(4), 8, true), pad(g.worst.toFixed(4), 13, true),
        pad(g.max, 4, true), pad((g.sum / (g.pixels * 4)).toFixed(5), 10, true),
      ].join("  "),
    );
  }
}

function printSizes(sizes) {
  const kb = (bytes) => `${bytes} bytes (${(bytes / 1024).toFixed(1)} KB)`;
  console.log("\nsize of the probe build (the player, its browser glue and the two exports)");
  console.log(`  cargo build --profile release-wasm   ${kb(sizes.cargo)}`);
  console.log(`  after wasm-bindgen                   ${kb(sizes.bindgen)}`);
  console.log(`  after wasm-opt -Oz                   ${kb(sizes.optimized)}`);
  console.log(`  brotli -q 11                         ${kb(sizes.brotli)}`);
  console.log(`  glue script, raw and brotli          ${sizes.glue} and ${sizes.glueBrotli} bytes`);
}

// ---- main ----

async function main() {
  const options = parseArgs(process.argv.slice(2));
  fs.mkdirSync(WORK, { recursive: true });
  const files = animationFiles(options.files);
  const sizes = options.build ? build() : readSizes();
  const playwright = loadPlaywright();
  const { server, port } = await serve(files);
  const report = { port, rows: [], smoke: {}, sizes, threshold: THRESHOLD, limitPercent: LIMIT_PERCENT };
  const problems = [];
  try {
    for (const kind of options.browsers) {
      const executable = findExecutable(kind, options.installBrowsers);
      problems.push(...(await compareBrowser(playwright, kind, executable, options, files, report)));
    }
  } finally {
    server.close();
  }

  printRows(report.rows);
  printSummary("by browser", summarize(report.rows, (r) => r.browser));
  printSummary("by file", summarize(report.rows, (r) => `${r.browser} ${r.file}`));
  printSummary("by device pixel ratio", summarize(report.rows, (r) => `${r.browser} dpr ${r.dpr}`));
  printSummary("by palette", summarize(report.rows, (r) => `${r.browser} ${r.palette}`));
  printSizes(sizes);

  let failed = false;
  for (const [kind, steps] of Object.entries(report.smoke)) {
    console.log(`\nmounted player in ${kind}`);
    for (const step of steps) {
      console.log(`  ${step.ok ? "ok  " : "FAIL"} ${step.name}${step.detail === undefined ? "" : `  ${JSON.stringify(step.detail)}`}`);
      if (!step.ok) failed = true;
    }
  }
  for (const problem of problems) console.log(`problem: ${problem}`);

  const over = report.rows.filter((r) => r.worstPercent > LIMIT_PERCENT);
  for (const r of over) {
    console.log(`over the limit: ${r.browser} ${r.file} ${r.palette} ${r.size} dpr ${r.dpr}: frame ${r.worstFrame} has ${r.worstPercent.toFixed(4)} percent`);
  }
  const differing = options.exact ? report.rows.filter((r) => r.max > 0) : [];
  for (const r of differing) {
    console.log(`not exact: ${r.browser} ${r.file} ${r.palette} ${r.size} dpr ${r.dpr}: ${r.differing} pixels differ, by up to ${r.max}`);
  }
  const total = report.rows.reduce((sum, r) => sum + r.frames, 0);
  const verdict = over.length === 0 && differing.length === 0 && !failed && problems.length === 0 ? "pass" : "fail";
  const rule = options.exact ? "exact: no pixel may differ" : `limit ${LIMIT_PERCENT} percent of the pixels of a frame`;
  console.log(`\n${total} frames compared in ${report.rows.length} configurations: ${verdict} (${rule})`);

  const { port: _port, ...saved } = report;
  fs.writeFileSync(options.out, `${JSON.stringify({ ...saved, verdict }, null, 1)}\n`);
  console.error(`report: ${options.out}`);
  process.exitCode = problems.length > 0 ? 2 : over.length > 0 || differing.length > 0 || failed ? 1 : 0;
}

main().catch((error) => {
  console.error(error.stack ?? error);
  process.exit(2);
});
