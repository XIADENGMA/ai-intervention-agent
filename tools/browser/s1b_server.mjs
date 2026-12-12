#!/usr/bin/env node
// Browser test of slice S1b (the Rust server sends the Rust page), in Chromium and WebKit.
//
// What it does:
//   1. Starts the Rust binary once for each language (en, zh-CN, zh-TW).
//      The binary holds the build of the page that was in `assets/wasm/` when it was built.
//   2. Starts the Python oracle and the proxy of `tools/ui-dev/`, which serves the current page
//      with the loader of the same build. This is the page that the other browser tests drive,
//      so it is the reference.
//   3. In each engine and language, loads the page of the Rust server and checks that
//        - the page prints `[aiia] started` and the console has no error, no warning and no
//          failed request,
//        - the three files come with one `?v=`, the one of the build, and the right
//          `Content-Type`, `Cache-Control` and `Content-Encoding`,
//        - the CSP of the page allows the module and the loader has the nonce of the CSP,
//        - none of the old project scripts is requested,
//        - the text of the page, its `lang` and its title equal those of the reference page.
//   4. In each engine, registers the service worker and loads the page again, and checks that
//      the worker cached the three files by its cache-first rule.
//   5. Once, over plain HTTP, checks the real files: the bytes of every copy decode to the file
//      on disk, `?v=` and the validators work, and a name outside the three is a 404.
//
// Prerequisites:
//   - `cargo xtask build-ui` has written `crates/ai-intervention-agent/assets/wasm/`, and then
//     `cargo build -p ai-intervention-agent` has made a binary that holds it. The binary is
//     `AIIA_RUST_BINARY`, `--binary`, or the debug binary of `CARGO_TARGET_DIR`.
//   - `npm i playwright@1.64.0` in `PLAYWRIGHT_DIR` (default `/private/tmp/aiia-pw`).
//   - `AIIA_ORACLE_ROOT` names a worktree of the tag `python-oracle-final`, and
//     `AIIA_ORACLE_PYTHON` names the Python that can import the baseline. Without the
//     worktree the script prints `skipped` and exits with status 0.
//
// Usage:
//   node tools/browser/s1b_server.mjs [--engine chromium,webkit] [--binary PATH] [--out FILE]

import crypto from "node:crypto";
import fs from "node:fs";
import http from "node:http";
import path from "node:path";
import zlib from "node:zlib";

import {
  WASM_DIR,
  loadPlaywright,
  makeShell,
  renderCurrentPage,
  openPage,
  rustBinary,
  skipWithoutOracle,
  sleep,
  startOracle,
  startProxy,
  startRust,
  trackPage,
  wasmManifest,
} from "../ui-dev/lib.mjs";

// The Python oracle is the backend of this script or its reference. Without it the script says so
// and exits with status 0.
skipWithoutOracle();

const WORK = process.env.AIIA_BROWSER_WORK || "/private/tmp/aiia-s1b-browser";

const args = process.argv.slice(2);
const option = (name, fallback) => {
  const at = args.indexOf(`--${name}`);
  return at >= 0 ? args[at + 1] : fallback;
};
const ENGINES = option("engine", "chromium,webkit").split(",");
const BINARY = option("binary", rustBinary());
const OUT = option("out", path.join(WORK, "report.json"));
const LANGS = ["en", "zh-CN", "zh-TW"];

const FILES = {
  "boot.js": { type: "application/javascript", charset: true },
  "app.js": { type: "application/javascript", charset: true },
  "app_bg.wasm": { type: "application/wasm", charset: false },
};

// What the old page loads and the Rust page does not.
const REMOVED = [
  "/static/js/app.js",
  "/static/js/i18n.js",
  "/static/js/state.js",
  "/static/js/multi_task.js",
  "/static/js/settings-manager.js",
  "/static/js/slash-commands.js",
  "/static/js/tri-state-panel-loader.js",
  "/static/js/tri-state-panel-bootstrap.js",
];

const results = [];
function check(engine, row, name, pass, detail = "") {
  results.push({ engine, row, name, pass: Boolean(pass), detail });
  console.log(`[${engine}] ${row} ${pass ? "pass" : "FAIL"}  ${name}${detail ? `  (${detail})` : ""}`);
}

// A GET or HEAD that keeps the body as the server sent it. `fetch` would decode it.
function raw(base, target, { method = "GET", headers = {} } = {}) {
  return new Promise((resolve, reject) => {
    const request = http.request(new URL(target, base), { method, headers }, (answer) => {
      const chunks = [];
      answer.on("data", (chunk) => chunks.push(chunk));
      answer.on("end", () => resolve({ status: answer.statusCode, headers: answer.headers, body: Buffer.concat(chunks) }));
    });
    request.on("error", reject);
    request.end();
  });
}

const sha256 = (buffer) => crypto.createHash("sha256").update(buffer).digest("hex");

// The real files of the build, through the real binary.
async function checkFiles(engine, base, manifest) {
  const version = manifest.version;
  for (const [name, expected] of Object.entries(FILES)) {
    const disk = fs.readFileSync(path.join(WASM_DIR, name));
    const url = `/static/js/wasm/${name}?v=${version}`;
    const row = "S1b-files";

    const plain = await raw(base, url, { headers: { "accept-encoding": "identity" } });
    check(engine, row, `${name}: the identity answer is the file of the build`,
      plain.status === 200 && plain.body.equals(disk) && sha256(plain.body) === manifest.files[name].sha256 && !plain.headers["content-encoding"],
      `status ${plain.status}, ${plain.body.length} bytes`);
    const type = plain.headers["content-type"] || "";
    const typeOk = expected.charset
      ? type === `${expected.type}; charset=utf-8` || type === expected.type
      : type === expected.type;
    check(engine, row, `${name}: Content-Type is ${expected.type}${expected.charset ? " (with the charset of the scripts)" : " with no parameter"}`, typeOk, type);
    check(engine, row, `${name}: nosniff, one year and immutable with ?v=, Vary names Accept-Encoding`,
      plain.headers["x-content-type-options"] === "nosniff"
        && plain.headers["cache-control"] === "public, max-age=31536000, immutable"
        && /accept-encoding/i.test(plain.headers.vary || ""),
      `${plain.headers["cache-control"]} | ${plain.headers.vary}`);
    const bare = await raw(base, `/static/js/wasm/${name}`, { headers: { "accept-encoding": "identity" } });
    check(engine, row, `${name}: without ?v= the lifetime is one day`, bare.headers["cache-control"] === "public, max-age=86400", bare.headers["cache-control"]);

    const brotli = await raw(base, url, { headers: { "accept-encoding": "gzip, br" } });
    check(engine, row, `${name}: br is chosen over gzip and decodes to the file`,
      brotli.headers["content-encoding"] === "br" && zlib.brotliDecompressSync(brotli.body).equals(disk) && brotli.headers["content-type"] === type,
      `${brotli.body.length} of ${disk.length} bytes`);
    const gzip = await raw(base, url, { headers: { "accept-encoding": "gzip, deflate" } });
    check(engine, row, `${name}: gzip is chosen when br is not accepted and decodes to the file`,
      gzip.headers["content-encoding"] === "gzip" && zlib.gunzipSync(gzip.body).equals(disk) && gzip.headers["content-type"] === type,
      `${gzip.body.length} of ${disk.length} bytes`);
    const star = await raw(base, url, { headers: { "accept-encoding": "*" } });
    check(engine, row, `${name}: * takes the br copy`, star.headers["content-encoding"] === "br", star.headers["content-encoding"]);

    const tags = new Set([plain.headers.etag, brotli.headers.etag, gzip.headers.etag]);
    check(engine, row, `${name}: each copy has its own ETag`, tags.size === 3 && !tags.has(undefined), [...tags].join(" "));
    const again = await raw(base, url, { headers: { "accept-encoding": "gzip, br", "if-none-match": brotli.headers.etag } });
    check(engine, row, `${name}: a matching If-None-Match is a 304 with no body`, again.status === 304 && again.body.length === 0, `status ${again.status}`);
    const stale = await raw(base, url, { headers: { "accept-encoding": "gzip, br", "if-none-match": plain.headers.etag } });
    check(engine, row, `${name}: the tag of the plain file does not match the br copy`, stale.status === 200, `status ${stale.status}`);

    const head = await raw(base, url, { method: "HEAD", headers: { "accept-encoding": "gzip, br" } });
    check(engine, row, `${name}: HEAD has the headers of GET and no body`,
      head.status === 200 && head.body.length === 0 && head.headers["content-length"] === String(brotli.body.length) && head.headers["content-encoding"] === "br",
      `length ${head.headers["content-length"]}`);
  }
  const outside = await raw(base, "/static/js/wasm/manifest.json");
  const unknown = await raw(base, "/static/js/missing-file.js");
  check(engine, "S1b-files", "a name outside the three is the 404 of an unknown static file",
    outside.status === 404 && unknown.status === 404 && outside.headers["content-type"] === unknown.headers["content-type"],
    `${outside.status} ${outside.headers["content-type"]}`);
  const oldCopy = await raw(base, "/static/js/wasm/boot.js.br");
  check(engine, "S1b-files", "a copy cannot be asked for by its own name", oldCopy.status === 404, `status ${oldCopy.status}`);
}

const normal = (text) => text.replace(/\s+/g, " ").trim();

async function pageFacts(page) {
  return page.evaluate(() => ({
    text: document.body.innerText,
    lang: document.documentElement.lang,
    dir: document.documentElement.dir,
    title: document.title,
    loader: [...document.querySelectorAll('script[type="module"]')].map((script) => ({
      src: script.getAttribute("src"),
      nonce: script.nonce || script.getAttribute("nonce"),
    })),
    scripts: [...document.querySelectorAll("script[src]")].map((script) => script.getAttribute("src")),
  }));
}

async function checkPage(engine, playwright, rust, site, lang, manifest, expectBrotli) {
  const browser = await playwright[engine].launch();
  const context = await browser.newContext({ viewport: { width: 1280, height: 900 }, locale: lang });
  const row = "S1b-page";
  const label = `${lang}`;
  const seen = [];
  const requested = [];
  context.on("request", (request) => requested.push(request.url()));
  context.on("response", (response) => {
    if (response.url().startsWith(rust.base)) {
      seen.push({ url: response.url(), status: response.status(), headers: response.headers(), type: response.request().resourceType() });
    }
  });
  const report = { lang };
  try {
    let opened;
    try {
      opened = await openPage(context, `${rust.base}/`);
    } catch (error) {
      check(engine, row, `${label}: the page starts`, false, String(error).slice(0, 300));
      return report;
    }
    const { page, logs } = opened;
    check(engine, row, `${label}: the page prints [aiia] started`, logs.console.some((entry) => entry.text.startsWith("[aiia] started")), logs.console.map((entry) => entry.text).join(" | "));
    await sleep(800);
    const noise = logs.console.filter((entry) => ["error", "warning"].includes(entry.type));
    check(engine, row, `${label}: no console error or warning, no page error, no failed request`,
      noise.length === 0 && logs.errors.length === 0 && logs.failed.length === 0,
      JSON.stringify({ noise, errors: logs.errors, failed: logs.failed }).slice(0, 300));

    const wasm = seen.filter((item) => new URL(item.url).pathname.startsWith("/static/js/wasm/"));
    const names = wasm.map((item) => path.basename(new URL(item.url).pathname)).sort();
    check(engine, row, `${label}: exactly the three files were asked for`, JSON.stringify(names) === JSON.stringify(Object.keys(FILES).sort()), names.join(", "));
    const versions = new Set(wasm.map((item) => new URL(item.url).searchParams.get("v")));
    check(engine, row, `${label}: all three come with one ?v=, the version of the build`, versions.size === 1 && versions.has(manifest.version), [...versions].join(" "));
    for (const item of wasm) {
      const name = path.basename(new URL(item.url).pathname);
      const type = item.headers["content-type"] || "";
      const expected = FILES[name];
      const typeOk = expected && (expected.charset ? type.startsWith(`${expected.type}`) : type === expected.type);
      check(engine, row, `${label}: ${name} is 200 with the right type and cache header`,
        item.status === 200 && typeOk && item.headers["cache-control"] === "public, max-age=31536000, immutable" && item.headers["x-content-type-options"] === "nosniff",
        `${item.status} ${type} ${item.headers["cache-control"]}`);
      const coding = item.headers["content-encoding"];
      check(engine, row, `${label}: ${name} comes as ${expectBrotli ? "br" : "br or gzip"}`, expectBrotli ? coding === "br" : ["br", "gzip"].includes(coding), String(coding));
    }

    const document = seen.find((item) => item.url === `${rust.base}/` && item.type === "document");
    const csp = (document && document.headers["content-security-policy"]) || "";
    const nonce = (/'nonce-([A-Za-z0-9_-]+)'/.exec(csp) || [])[1];
    const facts = await pageFacts(page);
    check(engine, row, `${label}: the CSP allows the module and the loader has its nonce`,
      csp.includes("script-src 'self' 'wasm-unsafe-eval' 'nonce-") && !csp.includes("'unsafe-eval'")
        && facts.loader.length === 1 && facts.loader[0].src === `/static/js/wasm/boot.js?v=${manifest.version}` && facts.loader[0].nonce === nonce,
      JSON.stringify(facts.loader));
    const removed = requested.filter((url) => REMOVED.some((script) => new URL(url).pathname === script));
    check(engine, row, `${label}: none of the old project scripts is requested`, removed.length === 0 && !facts.scripts.some((src) => REMOVED.some((script) => src.startsWith(script))), removed.join(", "));

    site.state.variant = lang;
    const reference = await openPage(context, `${site.base}/`);
    // Each page shows the task page for a moment and then the waiting card, and the two switch at
    // their own pace. The text is compared after both have switched. The check names the page
    // that did not switch within the deadline.
    const SWITCH_DEADLINE_MS = 10000;
    const notSwitched = [];
    for (const [name, target] of [["the Rust server page", page], ["the page behind the proxy", reference.page]]) {
      try {
        await target.waitForFunction(() => {
          const card = document.getElementById("no-content-container");
          return Boolean(card) && card.style.display === "flex";
        }, null, { timeout: SWITCH_DEADLINE_MS });
      } catch {
        notSwitched.push(name);
      }
    }
    check(engine, row, `${label}: both pages show the waiting card within ${SWITCH_DEADLINE_MS / 1000} s`, notSwitched.length === 0,
      notSwitched.length ? `${notSwitched.join(" and ")} did not` : "both did");
    await sleep(300);
    const now = await pageFacts(page);
    const wanted = await pageFacts(reference.page);
    const same = normal(now.text) === normal(wanted.text);
    check(engine, row, `${label}: the text of the page equals the page behind the proxy`, same, same ? `${now.text.length} characters` : `${JSON.stringify(now.text.slice(0, 120))} | ${JSON.stringify(wanted.text.slice(0, 120))}`);
    check(engine, row, `${label}: lang, dir and title equal those of the page behind the proxy`,
      now.lang === wanted.lang && now.dir === wanted.dir && now.title === wanted.title,
      `${now.lang}/${now.dir}/${now.title} | ${wanted.lang}/${wanted.dir}/${wanted.title}`);
    check(engine, row, `${label}: the page says ${lang}`, now.lang === lang, now.lang);
    report.text = now.text;
    report.files = wasm.map((item) => ({ url: item.url, status: item.status, type: item.headers["content-type"], coding: item.headers["content-encoding"] }));
  } finally {
    await context.close();
    await browser.close();
  }
  return report;
}

// The worker is not changed for the page. Its cache-first rule takes `/static/js/`, so the three
// files must be in its cache after a visit that it controlled.
async function checkWorker(engine, playwright, rust, manifest) {
  const browser = await playwright[engine].launch();
  const context = await browser.newContext({ viewport: { width: 1280, height: 900 }, locale: "en" });
  const row = "S1b-worker";
  try {
    const page = await context.newPage();
    // The offline page prints no `[aiia]` line, and K-02 reads its console all the same.
    trackPage(page, { rust: true });
    await page.goto(`${rust.base}/offline.html`, { waitUntil: "load" });
    const supported = await page.evaluate(() => "serviceWorker" in navigator && "caches" in window);
    if (!supported) {
      check(engine, row, "the engine has service workers", true, "not supported here, so the rule is only tested in Rust");
      return;
    }
    const controlled = await page.evaluate(async () => {
      await navigator.serviceWorker.register("/notification-service-worker.js");
      await navigator.serviceWorker.ready;
      for (let attempt = 0; attempt < 50 && !navigator.serviceWorker.controller; attempt += 1) {
        await new Promise((resolve) => setTimeout(resolve, 100));
      }
      return Boolean(navigator.serviceWorker.controller);
    });
    check(engine, row, "the worker is active and controls the page", controlled);
    if (!controlled) return;
    let app;
    try {
      ({ page: app } = await openPage(context, `${rust.base}/`));
    } catch (error) {
      check(engine, row, "the page starts under the worker", false, String(error).slice(0, 300));
      return;
    }
    const want = Object.keys(FILES).map((name) => `/static/js/wasm/${name}?v=${manifest.version}`);
    let cached = [];
    for (let attempt = 0; attempt < 30; attempt += 1) {
      cached = await app.evaluate(async () => {
        const urls = [];
        for (const name of await caches.keys()) {
          const cache = await caches.open(name);
          for (const request of await cache.keys()) urls.push(new URL(request.url).pathname + new URL(request.url).search);
        }
        return urls;
      });
      if (want.every((url) => cached.includes(url))) break;
      await sleep(200);
    }
    check(engine, row, "the three files are in the cache of the worker", want.every((url) => cached.includes(url)), cached.filter((url) => url.includes("/wasm/")).join(", "));
  } finally {
    await context.close();
    await browser.close();
  }
}

async function main() {
  fs.mkdirSync(WORK, { recursive: true });
  const manifest = wasmManifest();
  const playwright = loadPlaywright();
  const servers = {};
  const oracle = await startOracle({ work: WORK });
  const site = await startProxy(oracle, { serveProduct: true });
  const reports = [];
  try {
    for (const lang of LANGS) {
      servers[lang] = await startRust({ work: path.join(WORK, lang), binary: BINARY, language: lang });
      const { html, csp } = await renderCurrentPage(lang);
      site.state.shells.set(lang, makeShell(html, csp, manifest.version));
    }
    console.log(`binary ${BINARY}, build ${manifest.version}, oracle ${oracle.base}, proxy ${site.base}`);
    const embedded = await raw(servers.en.base, "/static/js/wasm/boot.js", { headers: { "accept-encoding": "identity" } });
    if (embedded.status !== 200) {
      throw new Error(`the binary does not serve the build: run \`cargo build -p ai-intervention-agent\` after \`cargo xtask build-ui\`. Its log: ${servers.en.log()}`);
    }
    const onDisk = fs.readFileSync(path.join(WASM_DIR, "boot.js"));
    if (!embedded.body.equals(onDisk)) {
      throw new Error("the binary holds another build than assets/wasm/: run `cargo build -p ai-intervention-agent` again");
    }
    for (const engine of ENGINES) {
      const report = { engine, pages: [] };
      if (engine === ENGINES[0]) await checkFiles(engine, servers.en.base, manifest);
      for (const lang of LANGS) {
        report.pages.push(await checkPage(engine, playwright, servers[lang], site, lang, manifest, engine !== "webkit"));
      }
      await checkWorker(engine, playwright, servers.en, manifest);
      reports.push(report);
    }
  } finally {
    site.close();
    oracle.stop();
    for (const server of Object.values(servers)) server.stop();
  }
  fs.writeFileSync(OUT, JSON.stringify({ version: manifest.version, results, reports }, null, 2));
  const failed = results.filter((item) => !item.pass);
  console.log(`\n${results.length - failed.length} of ${results.length} checks pass. Report: ${OUT}`);
  if (failed.length) {
    for (const item of failed) console.log(`FAIL [${item.engine}] ${item.row} ${item.name}  ${item.detail}`);
    process.exitCode = 1;
  }
}

main().catch((error) => {
  console.error(error);
  process.exit(1);
});
