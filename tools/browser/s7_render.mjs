#!/usr/bin/env node
// Browser test of slice S7 (rendering and task details), in Chromium and WebKit.
//
// What it does:
//   1. Starts the Python oracle and a proxy in front of it (`tools/ui-dev/lib.mjs`). The proxy
//      serves the Rust page at `site.base`. The oracle serves the old page at `oracle.base`.
//   2. The shell of the Rust page is the copy that `makeShell` makes, with the three scripts that
//      the template keeps: `mathjax-loader.js`, `marked.js` and
//      `prism.min.js` (`docs/rust-rewrite/frontend/s1-integration.md`). The copy of
//      `mathjax-loader.js` is cut to its first 68 lines, which is what the Rust page needs.
//   3. Runs the same text through `renderMarkdownContent` of the old page and through the Rust
//      `Render` seam, waits until the DOM and the network are quiet, and compares the DOM. The
//      comparison is the one of `crates/aiia-ui-render/tests/common/mod.rs` ("loose"): white space
//      between blocks does not count.
//   4. Checks the rows E-01 to E-12 of `parity-checklist.md`, the load of the details of a task and
//      the guards that the description holds.
//
// The viewer, the option boxes, the focus request and the countdown belong to slices that have not
// landed. The Rust page gets stand-ins for them (`description_probe`) that write to
// `window.__aiiaProbe`.
//
// Prerequisites:
//   - `cargo xtask build-ui` has written `crates/ai-intervention-agent/assets/wasm/`.
//   - `npm i playwright@1.64.0` in `PLAYWRIGHT_DIR` (default `/private/tmp/aiia-pw`).
//   - `AIIA_ORACLE_ROOT` names a worktree of the tag `python-oracle-final`, and
//     `AIIA_ORACLE_PYTHON` names the Python that can import the baseline. Without the
//     worktree the script prints `skipped` and exits with status 0.
//
// Usage:
//   [AIIA_S7_CORPUS=FILE] node tools/browser/s7_render.mjs [--engine chromium|webkit] [--only NAME] [--out FILE]
// Sections: corpus, security, zoom, shapes, code, math, details, guards.

import fs from "node:fs";
import path from "node:path";

import { FIXED_NONCE, REPO, allowNoise, captureConsole, loadPlaywright, makeShell, openPage, renderCurrentPage, skipWithoutOracle, sleep, startOracle, startProxy, wasmManifest } from "../ui-dev/lib.mjs";

// The Python oracle is the backend of this script or its reference. Without it the script says so
// and exits with status 0.
skipWithoutOracle();

// K-02: the console lines that this script provokes on purpose. Each pattern names a failure that
// a section injects. A line that no pattern names is listed at the end and counts as a finding.
allowNoise(/^Failed to load resource: the server responded with a status of 404 \(Not Found\) @ \/(?:api\/tasks\/[^/ ]+(?:\/images\/\d+)?|icons\/no-such-image\.png)$/, "a section asks for a task, a picture of a task and an icon that do not exist");
allowNoise(/^Load task details failed: Task not found$/, "a section opens the details of a task that is gone");
allowNoise(/^(?:Loading the image 'http:\/\/x\/y\.png' violates the following Content Security Policy directive: "img-src 'self' data: blob:"\. The action has been blocked\.|Refused to load http:\/\/x\/y\.png because it does not appear in the img-src directive of the Content Security Policy\.|\[JavaScript Error: "Content-Security-Policy: The page’s settings blocked the loading of a resource \(img-src\) at http:\/\/x\/y\.png because it violates the following directive: “img-src 'self' data: blob:”"\])$/, "the security section tries an image from another origin and the policy blocks it, and each engine words the line its own way");

const WORK = process.env.AIIA_BROWSER_WORK || "/private/tmp/aiia-ui-s7-browser";

const args = process.argv.slice(2);
const option = (name, fallback) => {
  const at = args.indexOf(`--${name}`);
  return at >= 0 ? args[at + 1] : fallback;
};
const ENGINES = option("engine", "chromium,webkit").split(",");
const ONLY = option("only", "");
const OUT = option("out", path.join(WORK, "report.json"));

const playwright = loadPlaywright();
const VERSION = wasmManifest().version;
const APP_URL = `/static/js/wasm/app.js?v=${VERSION}`;

// `AIIA_S7_CORPUS` names a file with a list of `{name, text}` to replay in place of the 115 prompts,
// for a bigger run (the texts of the recorded vectors, say).
const CORPUS = JSON.parse(fs.readFileSync(process.env.AIIA_S7_CORPUS || path.join(REPO, "tools/golden/js/inputs/ui_render_corpus.json"), "utf8"));

// The cases of the corpus that the two Markdown parsers do not agree on, and why. The same list
// as `crates/aiia-ui-render/tests/accepted_render_differences.tsv`, cut to the 115 cases. A
// browser parses `&notanentity;` as the legacy entity `&not` followed by text, which is the only
// place where the two outputs differ once they reach the DOM.
const ACCEPTED = new Map([["edge:html_entities", "legacy-entity"]]);

const results = [];
function check(engine, row, name, pass, detail = "") {
  results.push({ engine, row, name, pass: Boolean(pass), detail });
  console.log(`[${engine}] ${row} ${pass ? "pass" : "FAIL"}  ${name}${detail ? `  (${detail})` : ""}`);
}

// Runs before every script of every page of a context. `window.__s7` holds what the checks read.
function installHelpers() {
  const BLOCK = new Set(["br", "p", "li", "ul", "ol", "h1", "h2", "h3", "h4", "h5", "h6", "pre", "blockquote", "table", "thead", "tbody", "tr", "th", "td", "hr", "div"]);
  const VOID = new Set(["br", "hr", "img", "input"]);

  // One piece per tag and one per run of text, as `common/mod.rs` of the render crate has it.
  const flatten = (root) => {
    const out = [];
    const walk = (node) => {
      for (const child of node.childNodes) {
        if (child.nodeType === 3) {
          const last = out[out.length - 1];
          if (last && last.t !== undefined) last.t += child.data;
          else out.push({ t: child.data });
        } else if (child.nodeType === 1) {
          const name = child.localName;
          const attrs = [...child.attributes].map((attr) => `${attr.name}=${JSON.stringify(attr.value)}`).sort();
          out.push({ open: name, tag: `<${name}${attrs.length ? ` ${attrs.join(" ")}` : ""}>` });
          if (!VOID.has(name)) {
            walk(child);
            out.push({ close: name });
          }
        }
      }
    };
    walk(root);
    return out;
  };
  const nameOf = (piece) => (piece === undefined ? undefined : piece.open !== undefined ? piece.open : piece.close);
  const isBlock = (piece) => {
    const name = nameOf(piece);
    return name !== undefined && BLOCK.has(name);
  };
  const collapse = (text) => text.replace(/[ \t\n\r\f]+/g, " ");
  const loosen = (pieces) => {
    const out = [];
    let inPre = 0;
    pieces.forEach((piece, index) => {
      if (piece.open === "pre") inPre += 1;
      if (piece.close === "pre") inPre = Math.max(0, inPre - 1);
      if (piece.t === undefined) {
        out.push(piece);
        return;
      }
      let text = piece.t;
      if (inPre === 0) {
        text = collapse(text);
        if (index === 0 || isBlock(pieces[index - 1])) text = text.replace(/^ +/, "");
        if (isBlock(pieces[index + 1]) || index + 1 === pieces.length) text = text.replace(/ +$/, "");
      } else {
        text = text.replace(/\n+$/, "");
      }
      if (text !== "") out.push({ t: text });
    });
    return out;
  };
  const show = (piece) => (piece.open !== undefined ? piece.tag : piece.close !== undefined ? `</${piece.close}>` : JSON.stringify(piece.t));

  window.__alerted = 0;
  window.alert = () => {
    window.__alerted += 1;
  };
  window.__s7 = {
    // A fresh box on a stage that is fixed to the window, as wide on both pages. The layout of the
    // body differs between the pages (the old page makes it a flex box while it shows no task),
    // and a box that lies in the body would be laid out by it.
    mk(id) {
      const old = document.getElementById(id);
      if (old) old.remove();
      let stage = document.getElementById("s7-stage");
      if (!stage) {
        stage = document.createElement("div");
        stage.id = "s7-stage";
        stage.style.cssText = "position:fixed;left:0;top:0;width:672px;max-height:100vh;overflow:auto;z-index:2147483000;background:#fff;";
        document.body.appendChild(stage);
      }
      const box = document.createElement("div");
      box.id = id;
      box.style.cssText = "width:640px;padding:8px;background:#fff;color:#000;font:16px/1.5 Helvetica,Arial,sans-serif;position:relative;";
      stage.appendChild(box);
      return true;
    },
    // Show the box of the task on a page that is in the state of no task, and lay the body out
    // the same way, so that MathJax measures the same fonts on both pages. A rule of the style
    // sheet beats any inline `display` that a script writes later.
    forceContent() {
      if (window.__s7ForcedContent) return true;
      window.__s7ForcedContent = true;
      const sheet = document.styleSheets[0];
      sheet.insertRule("#content-container { display: block !important; }", sheet.cssRules.length);
      sheet.insertRule("body.no-content-mode { display: block !important; }", sheet.cssRules.length);
      return true;
    },
    tokens(id, mode) {
      const box = document.getElementById(id);
      if (!box) return null;
      const pieces = flatten(box);
      return (mode === "strict" ? pieces : loosen(pieces)).map(show);
    },
    dataset(id) {
      const box = document.getElementById(id);
      return box ? { ...box.dataset } : null;
    },
    html(id) {
      const box = document.getElementById(id);
      return box ? box.innerHTML : null;
    },
    frames() {
      return new Promise((resolve) => requestAnimationFrame(() => requestAnimationFrame(resolve)));
    },
  };
}

// What a context asked for, and how many of the scripts that load late are still on the way.
function trackNet(context) {
  const urls = [];
  const bad = [];
  let inflight = 0;
  const late = (url) => /\/static\/js\/(prism-components\/|tex-mml-chtml|prism\.min)/.test(url);
  context.on("request", (request) => {
    urls.push(request.url());
    if (late(request.url())) inflight += 1;
  });
  context.on("response", (response) => {
    if (response.status() >= 400) bad.push(`${response.status()} ${response.url().replace(/^https?:\/\/[^/]+/, "")}`);
  });
  context.on("requestfinished", (request) => {
    if (late(request.url())) inflight -= 1;
  });
  context.on("requestfailed", (request) => {
    if (late(request.url())) inflight -= 1;
  });
  return {
    urls,
    bad,
    inflight: () => inflight,
    mark: () => urls.length,
    since: (mark) => urls.slice(mark),
    count: (pattern, mark = 0) => urls.slice(mark).filter((url) => pattern.test(url)).length,
  };
}

// Wait until the element has not changed for `quietMs` and no late script is on the way.
async function settleElement(side, id, quietMs) {
  const { page, net } = side;
  let last = null;
  const t0 = Date.now();
  let since = t0;
  for (;;) {
    const html = await page.evaluate(async (id) => {
      await window.__s7.frames();
      return window.__s7.html(id);
    }, id);
    if (html !== last || net.inflight() > 0) {
      last = html;
      since = Date.now();
    } else if (Date.now() - since >= quietMs) {
      return;
    }
    if (Date.now() - t0 > 60000) throw new Error(`the element ${id} did not settle`);
    await sleep(50);
  }
}

const hasMathMarks = (text) => /[$\\]/.test(text);

const KEEP = ["mathjax-loader.js", "marked.js", "prism.min.js"];

// The shell of the Rust page, made from the page the current binary renders: `makeShell` strips
// every script, and the three that the template of the Rust page keeps are put back where they were.
function renderShell(html, csp, version) {
  const kept = [];
  const marked = html.replace(/<script\b[^>]*\bsrc="[^"]*"[^>]*>\s*<\/script>/g, (tag) => {
    if (!KEEP.some((file) => tag.includes(`/static/js/${file}`))) return tag;
    kept.push(tag);
    return `<!--s7-keep-${kept.length - 1}-->`;
  });
  const shell = makeShell(marked, csp, version);
  const original = /nonce-([A-Za-z0-9_-]+)/.exec(csp)[1];
  let out = shell.html;
  kept.forEach((tag, index) => {
    out = out.replace(`<!--s7-keep-${index}-->`, tag.split(original).join(FIXED_NONCE));
  });
  return { html: out, csp: shell.csp };
}

// `task`: a task to create through the API before any page opens, as the body of `POST /api/tasks`.
async function startRenderSite({ work, prompt, task }) {
  const oracle = await startOracle({ work, prompt, options: "A|||B" });
  try {
    if (task) {
      const answer = await fetch(`${oracle.base}/api/tasks`, { method: "POST", headers: { "content-type": "application/json" }, body: JSON.stringify(task) });
      if (answer.status !== 200) throw new Error(`the oracle refused the task: ${answer.status} ${await answer.text()}`);
    }
    const site = await startProxy(oracle, { serveProduct: true });
    await oracle.render("en");
    const { html, csp } = await renderCurrentPage("en");
    site.state.shells.set("auto", renderShell(html, csp, VERSION));
    return {
      oracle,
      site,
      stop: () => {
        site.close();
        oracle.stop();
      },
    };
  } catch (error) {
    oracle.stop();
    throw error;
  }
}

// The first 68 lines of `mathjax-loader.js`: the config of MathJax, the three state flags and
// `_mathJaxTypeset`. Everything after them moved to Rust.
const TRIMMED_MATHJAX = `${fs.readFileSync(path.join(REPO, "src/ai_intervention_agent/static/js/mathjax-loader.js"), "utf8").split("\n").slice(0, 68).join("\n")}\n`;

async function openOld(context, url) {
  const page = await context.newPage();
  const logs = { console: [], errors: [] };
  captureConsole(page, logs);
  page.on("pageerror", (error) => logs.errors.push(String(error)));
  for (let attempt = 0; attempt < 6; attempt += 1) {
    const response = await page.goto(url, { waitUntil: "load" });
    if (response && response.status() !== 429) break;
    await sleep(4000);
  }
  await sleep(900);
  return { page, logs };
}

const call = (page, name, ...rest) =>
  page.evaluate(
    async ({ appUrl, name, rest }) => {
      const glue = await import(appUrl);
      return glue[name](...rest);
    },
    { appUrl: APP_URL, name, rest },
  );

// A Rust page and an old page, each in a context of its own so that the caches do not mix.
//   trimmed: serve the cut `mathjax-loader.js` to the Rust page.
async function openPair(browser, running, { trimmed = true } = {}) {
  const make = async () => {
    // The old page registers a service worker, and every request that the worker passes on shows
    // up twice in the network log. Neither page needs it here.
    const context = await browser.newContext({ viewport: { width: 1280, height: 900 }, locale: "en-US", serviceWorkers: "block" });
    await context.addInitScript(installHelpers);
    // WebKit does not know the permission names, and a context that was given them fails at the
    // first page.
    if (browser.browserType().name() === "chromium") {
      await context.grantPermissions(["clipboard-read", "clipboard-write"]);
    }
    return context;
  };
  const freshContext = await make();
  const oldContext = await make();
  if (trimmed) {
    await freshContext.route("**/static/js/mathjax-loader.js*", (route) =>
      route.fulfill({ status: 200, contentType: "text/javascript; charset=utf-8", body: TRIMMED_MATHJAX }),
    );
  }
  const freshNet = trackNet(freshContext);
  const oldNet = trackNet(oldContext);
  const fresh = await openPage(freshContext, `${running.site.base}/`);
  await sleep(600);
  const old = await openOld(oldContext, `${running.oracle.base}/`);
  await call(fresh.page, "description_probe");
  return {
    fresh: { ...fresh, net: freshNet, context: freshContext },
    old: { ...old, net: oldNet, context: oldContext },
    close: async () => {
      await freshContext.close();
      await oldContext.close();
    },
  };
}

function tokenDiff(rust, old) {
  const n = Math.min(rust.length, old.length);
  let at = 0;
  while (at < n && rust[at] === old[at]) at += 1;
  if (at === rust.length && at === old.length) return "equal";
  const context = (list) => JSON.stringify(list.slice(Math.max(0, at - 2), at + 5).join(" "));
  return `token ${at} of ${rust.length}/${old.length}: rust ${context(rust)} against old ${context(old)}`;
}

// Put `text` into a fresh box on both pages by the path of `renderMarkdownContent`, wait, and read
// both boxes.
async function renderBoth(pair, id, text, { quiet } = {}) {
  await Promise.all([pair.fresh.page.evaluate((id) => window.__s7.mk(id), id), pair.old.page.evaluate((id) => window.__s7.mk(id), id)]);
  const [accepted] = await Promise.all([
    call(pair.fresh.page, "description_render", id, text),
    pair.old.page.evaluate(
      ([id, text]) => {
        // eslint-disable-next-line no-undef
        renderMarkdownContent(document.getElementById(id), text, true);
        return true;
      },
      [id, text],
    ),
  ]);
  const wait = quiet ?? (hasMathMarks(text) ? 1300 : 160);
  await Promise.all([settleElement(pair.fresh, id, wait), settleElement(pair.old, id, wait)]);
  return read(pair, id, accepted);
}

async function read(pair, id, accepted = true) {
  const side = async (page) => ({
    strict: await page.evaluate((id) => window.__s7.tokens(id, "strict"), id),
    loose: await page.evaluate((id) => window.__s7.tokens(id, "loose"), id),
    dataset: await page.evaluate((id) => window.__s7.dataset(id), id),
  });
  const [rust, old] = await Promise.all([side(pair.fresh.page), side(pair.old.page)]);
  return { accepted, rust, old, same: JSON.stringify(rust.loose) === JSON.stringify(old.loose), identical: JSON.stringify(rust.strict) === JSON.stringify(old.strict) };
}

// The contexts of this script block service workers. The notification manager of S8 registers one
// since the join, as the old page does, and the engine warns about each registration it blocks.
// That warning shows that the registration was tried. It is not noise of the page.
const noise = (logs) => logs.console.filter((entry) => ["error", "warning"].includes(entry.type) && !/^Service Worker registration blocked/.test(entry.text));

// The error and warning lines of the Rust page that the old page did not write too. The port is
// not part of a line.
// The proxy writes the reason phrase of a status as Node does (`Not Found`) and the oracle writes it
// as Flask does (`NOT FOUND`), so the case of a line does not count either.
const plainLine = (entry) => entry.text.replace(/127\.0\.0\.1:\d+/g, "HOST").toLowerCase();
const extraNoise = (pair) => {
  const old = new Set(noise(pair.old.logs).map(plainLine));
  return noise(pair.fresh.logs).map(plainLine).filter((line) => !old.has(line));
};

const probeLog = (page) => page.evaluate(() => window.__aiiaProbe || []);

// E-01.
async function corpusSection(E, shared) {
  const { pair } = shared;
  let identical = 0;
  let loose = 0;
  const accepted = [];
  const failed = [];
  for (const [index, entry] of CORPUS.entries()) {
    const outcome = await renderBoth(pair, `c${index}`, entry.text);
    const datasetSame = JSON.stringify(outcome.rust.dataset) === JSON.stringify(outcome.old.dataset);
    if (outcome.same && datasetSame) {
      if (outcome.identical) identical += 1;
      else loose += 1;
    } else if (ACCEPTED.has(entry.name)) {
      accepted.push(entry.name);
    } else {
      failed.push(entry.name);
      check(E, "E-01", `case ${entry.name}`, false, datasetSame ? tokenDiff(outcome.rust.loose, outcome.old.loose) : `dataset ${JSON.stringify(outcome.rust.dataset)} against ${JSON.stringify(outcome.old.dataset)}`);
    }
  }
  check(E, "E-01", `the ${CORPUS.length} prompts of the corpus give the same DOM as the oracle`, failed.length === 0, `${identical} identical, ${loose} equal apart from white space between blocks, ${accepted.length} accepted (${accepted.join(", ")}), ${failed.length} different`);
  check(E, "E-01", "the Rust page logged no error or warning that the old page did not log too", extraNoise(pair).length === 0 && pair.fresh.logs.errors.length === 0, JSON.stringify([extraNoise(pair), pair.fresh.logs.errors, pair.fresh.net.bad, pair.old.net.bad, noise(pair.old.logs).map(plainLine)]).slice(0, 700));
}

// E-02, E-03 and E-04.
async function securitySection(E, shared) {
  const { pair } = shared;

  // E-02
  const hostile = {
    img: "before <img src=x onerror=alert(1)> after",
    script: "before <script>window.__xss = 1</script> after",
    br: "line one<br>line two",
    all: "A <img src=x onerror=alert(1)> B <script>alert(2)</script> C<br>D <svg onload=alert(3)></svg> E",
  };
  for (const [name, text] of Object.entries(hostile)) {
    const outcome = await renderBoth(pair, `h-${name}`, text);
    const probe = await pair.fresh.page.evaluate((id) => {
      const box = document.getElementById(id);
      return { images: box.querySelectorAll("img, script, svg").length, breaks: box.querySelectorAll("br").length, alerted: window.__alerted, xss: window.__xss || 0 };
    }, `h-${name}`);
    const wantBreaks = name === "br" || name === "all" ? 1 : 0;
    check(E, "E-02", `hostile markup "${name}" gives the DOM of the oracle`, outcome.same, outcome.same ? "" : tokenDiff(outcome.rust.loose, outcome.old.loose));
    check(E, "E-02", `hostile markup "${name}" makes no element and runs nothing`, probe.images === 0 && probe.breaks === wantBreaks && probe.alerted === 0 && probe.xss === 0, JSON.stringify(probe));
  }

  // E-03
  const links = [
    "[http](http://example.com/a)",
    "[https](https://example.com/b)",
    "[mail](mailto:a@example.com)",
    "[tel](tel:+123456)",
    "[hash](#section)",
    "[js](javascript:alert(1))",
    "[data](data:text/html,hello)",
    "[mixed](JaVaScRiPt:alert(1))",
    "[tab](java\tscript:alert(1))",
    "[vb](vbscript:msgbox(1))",
  ].join(" and ");
  const linked = await renderBoth(pair, "links", links);
  const shape = await pair.fresh.page.evaluate(() => {
    const box = document.getElementById("links");
    const anchors = [...box.querySelectorAll("a")];
    return {
      hrefs: anchors.map((a) => a.getAttribute("href")),
      external: anchors.filter((a) => /^https?:/i.test(a.getAttribute("href") || "")).map((a) => [a.getAttribute("target"), a.getAttribute("rel")]),
      text: box.textContent,
    };
  });
  check(E, "E-03", "the links give the DOM of the oracle", linked.same, linked.same ? "" : tokenDiff(linked.rust.loose, linked.old.loose));
  const kept = JSON.stringify(shape.hrefs) === JSON.stringify(["http://example.com/a", "https://example.com/b", "mailto:a@example.com", "tel:+123456", "#section"]);
  check(E, "E-03", "http, https, mailto, tel and # are kept and nothing else is a link", kept, JSON.stringify(shape.hrefs));
  check(E, "E-03", "external links open in a new tab with noopener noreferrer", shape.external.length === 2 && shape.external.every(([target, rel]) => target === "_blank" && /noopener/.test(rel) && /noreferrer/.test(rel)), JSON.stringify(shape.external));
  check(E, "E-03", "a link that is dropped leaves its text", ["js", "data", "mixed", "vb"].every((word) => shape.text.includes(word)), shape.text.slice(0, 120));

  // E-04
  const png = "data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNkYPhfDwAChwGA60e6kgAAAABJRU5ErkJggg==";
  const origin = new URL(pair.fresh.page.url()).origin;
  const oldOrigin = new URL(pair.old.page.url()).origin;
  const images = (base) => `![inline](${png}) ![same](/icons/icon-96.png) ![web](${base}/icons/icon-72.png) ![ftp](ftp://example.com/a.png) ![js](javascript:alert(1)) ![blob](blob:http://x/y)`;
  await Promise.all([pair.fresh.page.evaluate((id) => window.__s7.mk(id), "images"), pair.old.page.evaluate((id) => window.__s7.mk(id), "images")]);
  await Promise.all([
    call(pair.fresh.page, "description_render", "images", images(origin)),
    pair.old.page.evaluate(([id, text]) => {
      renderMarkdownContent(document.getElementById(id), text, true);
    }, ["images", images(oldOrigin)]),
  ]);
  await Promise.all([settleElement(pair.fresh, "images", 400), settleElement(pair.old, "images", 400)]);
  const picture = async (page) =>
    page.evaluate(() => {
      const box = document.getElementById("images");
      return { sources: [...box.querySelectorAll("img")].map((img) => img.getAttribute("src").replace(location.origin, "ORIGIN")), text: box.textContent };
    });
  const [rustImages, oldImages] = await Promise.all([picture(pair.fresh.page), picture(pair.old.page)]);
  check(E, "E-04", "images with data:image/, a same-origin path and http are kept", rustImages.sources.length === 3 && rustImages.sources[0].startsWith("data:image/png") && rustImages.sources[1] === "/icons/icon-96.png" && rustImages.sources[2] === "ORIGIN/icons/icon-72.png", JSON.stringify(rustImages.sources.map((src) => src.slice(0, 40))));
  check(E, "E-04", "an ftp, javascript and blob image is dropped and its alt text stays", ["ftp", "js", "blob"].every((word) => rustImages.text.includes(word)) && !rustImages.text.includes("ftp://"), JSON.stringify(rustImages.text));
  check(E, "E-04", "the images give the DOM of the oracle", JSON.stringify(rustImages) === JSON.stringify(oldImages), JSON.stringify([rustImages.text, oldImages.text]));
  const imageTokens = await read(pair, "images");
  const normalize = (tokens, base) => tokens.map((token) => token.split(base).join("ORIGIN"));
  const sameTokens = JSON.stringify(normalize(imageTokens.rust.loose, origin)) === JSON.stringify(normalize(imageTokens.old.loose, oldOrigin));
  check(E, "E-04", "the zoom attributes of the images are those of the oracle", sameTokens, sameTokens ? "" : tokenDiff(normalize(imageTokens.rust.loose, origin), normalize(imageTokens.old.loose, oldOrigin)));
}

// E-05.
async function zoomSection(E, shared) {
  const { pair } = shared;
  const text = "![an icon](/icons/icon-96.png)\n\n[![linked](/icons/icon-72.png)](https://example.com/)\n\n![gone](/icons/no-such-image.png)";
  await renderBoth(pair, "zoom", text, { quiet: 500 });
  const attributes = (page) =>
    page.evaluate(() => [...document.querySelectorAll("#zoom img")].map((img) => ({ alt: img.alt, zoom: img.getAttribute("data-aiia-zoom"), tab: img.getAttribute("tabindex"), role: img.getAttribute("role"), label: img.getAttribute("aria-label") })));
  const [rustImages, oldImages] = await Promise.all([attributes(pair.fresh.page), attributes(pair.old.page)]);
  check(E, "E-05", "the first picture is made ready to open and the linked and the broken one are not", JSON.stringify(rustImages) === JSON.stringify(oldImages) && rustImages.length === 3 && rustImages[0].zoom === "1" && rustImages[1].zoom === null && rustImages[2].zoom === null, JSON.stringify(rustImages));

  const rustOrigin = new URL(pair.fresh.page.url()).origin;
  const oldOrigin = new URL(pair.old.page.url()).origin;
  const oldOpened = () =>
    pair.old.page.evaluate(() => {
      const modal = document.getElementById("image-modal");
      const image = document.getElementById("modal-image");
      return { shown: modal.classList.contains("show"), src: image.getAttribute("src"), alt: image.getAttribute("alt") };
    });
  const closeOld = () => pair.old.page.evaluate(() => closeImageModal());
  const rustOpened = async (from) => (await probeLog(pair.fresh.page)).slice(from).filter((entry) => entry.kind === "viewer-open");
  const mark = async () => (await probeLog(pair.fresh.page)).length;
  const same = (rust, old) => rust.length === 1 && old.shown && rust[0].src.replace(rustOrigin, "ORIGIN") === old.src.replace(oldOrigin, "ORIGIN") && rust[0].alt === old.alt && rust[0].alt === "an icon";

  // click
  let from = await mark();
  await pair.fresh.page.click("#zoom img[data-aiia-zoom]");
  await pair.old.page.click("#zoom img[data-aiia-zoom]");
  await sleep(150);
  let rust = await rustOpened(from);
  let old = await oldOpened();
  check(E, "E-05", "a click on the picture opens the zoom with its address and its alt text", same(rust, old), JSON.stringify({ rust, old }));
  await closeOld();

  // Enter, Space, and keys that must not open it
  const press = async (key, expectOpen) => {
    from = await mark();
    await pair.fresh.page.focus("#zoom img[data-aiia-zoom]");
    await pair.old.page.focus("#zoom img[data-aiia-zoom]");
    await pair.fresh.page.keyboard.press(key);
    await pair.old.page.keyboard.press(key);
    await sleep(150);
    rust = await rustOpened(from);
    old = await oldOpened();
    const ok = expectOpen ? same(rust, old) : rust.length === 0 && !old.shown;
    await closeOld();
    return ok;
  };
  check(E, "E-05", "Enter on the focused picture opens the zoom", await press("Enter", true));
  check(E, "E-05", "Space on the focused picture opens the zoom", await press(" ", true));
  check(E, "E-05", "Shift+Enter opens nothing", await press("Shift+Enter", false));
  check(E, "E-05", "Tab opens nothing", await press("Tab", false));

  // The keys that the picture leaves to others and the keys that it takes (r903). A listener on the
  // document runs after the handler of the picture, so `defaultPrevented` there says whether the
  // picture took the key. Both pages must agree on every key.
  const keyOutcome = async (key) => {
    from = await mark();
    for (const page of [pair.fresh.page, pair.old.page]) {
      await page.evaluate(() => {
        window.__gKeys = [];
        window.__gWatch = (event) => window.__gKeys.push(event.defaultPrevented);
        document.addEventListener("keydown", window.__gWatch);
      });
      await page.focus("#zoom img[data-aiia-zoom]");
      await page.keyboard.press(key);
    }
    await sleep(150);
    const seen = {
      rust: { opened: (await rustOpened(from)).length, prevented: await pair.fresh.page.evaluate(() => window.__gKeys) },
      old: { opened: Number((await oldOpened()).shown), prevented: await pair.old.page.evaluate(() => window.__gKeys) },
    };
    for (const page of [pair.fresh.page, pair.old.page]) await page.evaluate(() => document.removeEventListener("keydown", window.__gWatch));
    await closeOld();
    return seen;
  };
  const taking = [
    ["Enter", 1, true],
    [" ", 1, true],
    ["Control+Enter", 0, null],
    ["Meta+Enter", 0, null],
    ["Alt+Enter", 0, null],
    ["a", 0, false],
    ["ArrowDown", 0, false],
    // The page takes Escape and Meta+Enter itself (a shortcut of the page), so only the zoom and
    // the agreement with the old page count for these.
    ["Escape", 0, null],
    // Backspace is left out: WebKit goes back in the history on it and leaves the page.
    ["Delete", 0, false],
  ];
  for (const [key, opens, prevents] of taking) {
    const seen = await keyOutcome(key);
    const agree = JSON.stringify(seen.rust) === JSON.stringify(seen.old);
    const asked = seen.rust.opened === opens && (prevents === null || seen.rust.prevented.every((flag) => flag === prevents));
    check(E, "E-05", `${key === " " ? "Space" : key} ${opens ? "opens the zoom and takes the key" : "opens nothing"}${prevents === false ? " and leaves the key alone" : ""}`, agree && asked, JSON.stringify(seen));
  }
  // A key that somebody else took before the picture saw it opens nothing.
  from = await mark();
  for (const page of [pair.fresh.page, pair.old.page]) {
    await page.evaluate(() => {
      window.__gTake = (event) => event.preventDefault();
      window.addEventListener("keydown", window.__gTake, true);
    });
    await page.focus("#zoom img[data-aiia-zoom]");
    await page.keyboard.press("Enter");
  }
  await sleep(150);
  const tookOld = (await oldOpened()).shown;
  const tookRust = (await rustOpened(from)).length;
  for (const page of [pair.fresh.page, pair.old.page]) await page.evaluate(() => window.removeEventListener("keydown", window.__gTake, true));
  await closeOld();
  check(E, "E-05", "an Enter that somebody else already took opens nothing", tookRust === 0 && !tookOld, JSON.stringify({ tookRust, tookOld }));

  // A picture inside a link does what its link does. The click is kept from leaving the page.
  const clickLinked = (page) =>
    page.evaluate(() => {
      const box = document.getElementById("zoom");
      const stop = (event) => event.preventDefault();
      box.addEventListener("click", stop);
      document.querySelector("#zoom a img").click();
      box.removeEventListener("click", stop);
    });
  from = await mark();
  await clickLinked(pair.fresh.page);
  await clickLinked(pair.old.page);
  await sleep(150);
  old = await oldOpened();
  check(E, "E-05", "a picture inside a link opens no zoom", (await rustOpened(from)).length === 0 && !old.shown);

  // A new message closes a zoom that came from the old one. `renderMarkdownContent` does nothing
  // for a box that it painted before, so the new message goes into a box of its own.
  await pair.old.page.click("#zoom img[data-aiia-zoom]");
  await sleep(150);
  const wasOpen = (await oldOpened()).shown;
  from = await mark();
  await Promise.all([pair.fresh.page.evaluate((id) => window.__s7.mk(id), "zoom2"), pair.old.page.evaluate((id) => window.__s7.mk(id), "zoom2")]);
  await call(pair.fresh.page, "description_render", "zoom2", "A new message");
  await pair.old.page.evaluate(() => renderMarkdownContent(document.getElementById("zoom2"), "A new message", true));
  await sleep(400);
  const closes = (await probeLog(pair.fresh.page)).slice(from).filter((entry) => entry.kind === "viewer-close").length;
  const stillOpen = (await oldOpened()).shown;
  check(E, "E-05", "a new message closes the zoom that came from the old one, and asks the viewer to do it", wasOpen && !stillOpen && closes === 1, `old page: open before ${wasOpen}, open after ${stillOpen}. Rust page: ${closes} close requests`);

  // A picture that fails after it was made ready loses the offer (r903). The error event is fired
  // by hand on a picture that loaded: the handler takes the four attributes off.
  await renderBoth(pair, "zoom3", "![late](/icons/icon-96.png)", { quiet: 500 });
  const offered = (page) =>
    page.evaluate(() => {
      const image = document.querySelector("#zoom3 img");
      return ["data-aiia-zoom", "tabindex", "role", "aria-label"].map((name) => image.hasAttribute(name));
    });
  const before = [await offered(pair.fresh.page), await offered(pair.old.page)];
  for (const page of [pair.fresh.page, pair.old.page]) await page.evaluate(() => document.querySelector("#zoom3 img").dispatchEvent(new Event("error")));
  const after = [await offered(pair.fresh.page), await offered(pair.old.page)];
  check(E, "E-05", "a picture that fails after it was made ready loses all four marks, as on the old page", before.every((row) => row.every(Boolean)) && after.every((row) => row.every((flag) => !flag)), JSON.stringify({ before, after }));
}

// E-06 and E-07.
async function shapesSection(E, shared) {
  const { pair } = shared;
  const mixed = [
    "**“引号内”**后面 and *强调*文字 and 这是**加粗**的文本",
    "",
    "~~strike~~ and ~single~ and ~~a *b* c~~",
    "",
    "| a | b |",
    "|---|:-:|",
    "| 1 | 2 |",
    "",
    "- [x] done",
    "- [ ] todo",
    "",
    "Visit https://example.com/path?q=1&r=2 or www.example.org or mail me@example.com",
    "",
    "line one  ",
    "line two\\",
    "line three",
  ].join("\n");
  const outcome = await renderBoth(pair, "shapes", mixed);
  check(E, "E-06", "CJK emphasis, strike, tables, task lists, bare URLs and hard breaks give the DOM of the oracle", outcome.same, outcome.same ? "" : tokenDiff(outcome.rust.loose, outcome.old.loose));
  const marks = await pair.fresh.page.evaluate(() => {
    const box = document.getElementById("shapes");
    return { strike: box.querySelectorAll("del, s").length, table: box.querySelectorAll("table").length, tasks: box.querySelectorAll("input[type=checkbox]").length, links: box.querySelectorAll("a").length, breaks: box.querySelectorAll("br").length, strong: box.querySelectorAll("strong").length };
  });
  check(E, "E-06", "the page has strike, a table, two task boxes, links and breaks", marks.strike >= 1 && marks.table === 1 && marks.tasks === 2 && marks.links >= 2 && marks.breaks >= 2 && marks.strong >= 2, JSON.stringify(marks));

  // E-07
  const filler = (length) => {
    const line = "A line of plain words that has no Markdown in it at all.\n";
    return line.repeat(Math.ceil(length / line.length)).slice(0, length);
  };
  for (const length of [200000, 200001, 250000]) {
    const result = await renderBoth(pair, `long${length}`, filler(length), { quiet: 300 });
    const block = await pair.fresh.page.evaluate((id) => {
      const box = document.getElementById(id);
      return { children: box.children.length, first: box.firstElementChild ? box.firstElementChild.tagName : null, cls: box.firstElementChild ? box.firstElementChild.className : null, length: box.textContent.length };
    }, `long${length}`);
    const oldBlock = await pair.old.page.evaluate((id) => {
      const box = document.getElementById(id);
      return { children: box.children.length, first: box.firstElementChild ? box.firstElementChild.tagName : null, cls: box.firstElementChild ? box.firstElementChild.className : null, length: box.textContent.length };
    }, `long${length}`);
    // The text length is not compared: a line break of the Markdown path is `<br>` and a newline
    // on the Rust side and `<br>` alone on the old side, and the newline is not drawn.
    const shape = ({ children, first, cls }) => ({ children, first, cls });
    check(E, "E-07", `a prompt of ${length} characters gives the DOM of the oracle`, result.same && JSON.stringify(shape(block)) === JSON.stringify(shape(oldBlock)), result.same ? JSON.stringify([block, oldBlock]) : tokenDiff(result.rust.loose, result.old.loose));
  }
}

const PYTHON = "```python\nimport os\n\ndef greet(name):\n    return f\"hello {name}\"\n\nfor i in range(3):\n    print(greet(i))\n```";

// The sequence of states of a copy button after a click: each different outerHTML, with the time.
async function copyTimeline(page, selector) {
  await page.evaluate((selector) => {
    const button = document.querySelector(selector);
    window.__timeline = [{ at: 0, html: button.outerHTML }];
    const t0 = performance.now();
    new MutationObserver(() => {
      const html = button.outerHTML;
      if (html !== window.__timeline[window.__timeline.length - 1].html) window.__timeline.push({ at: Math.round(performance.now() - t0), html });
    }).observe(button, { attributes: true, childList: true, subtree: true, characterData: true });
  }, selector);
  await page.click(selector);
  await sleep(3000);
  return page.evaluate(() => window.__timeline);
}

// The page has no Clipboard API, and `execCommand` records the helper that holds the text.
function noClipboard() {
  Object.defineProperty(navigator, "clipboard", { configurable: true, value: undefined });
  window.__exec = [];
  document.execCommand = (command) => {
    const helper = document.activeElement;
    window.__exec.push({
      command,
      tag: helper ? helper.tagName : null,
      value: helper && helper.tagName === "TEXTAREA" ? helper.value : null,
      readonly: helper ? helper.getAttribute("readonly") : null,
      hidden: helper ? helper.getAttribute("aria-hidden") : null,
      position: helper ? helper.style.position : null,
      offscreen: helper ? [helper.style.top, helper.style.left] : null,
      attached: helper ? document.body.contains(helper) : null,
    });
    return true;
  };
}

// Clicks a copy button while a text box holds the focus, and reports what the copy left behind.
async function copyThroughSelection(page, selector) {
  return page.evaluate(async (selector) => {
    const probe = document.createElement("input");
    probe.id = "focus-probe";
    document.body.appendChild(probe);
    probe.focus();
    const button = document.querySelector(selector);
    const helpers = () => document.querySelectorAll("textarea[readonly]").length;
    const before = helpers();
    button.click();
    const sync = window.__exec.length;
    await new Promise((resolve) => setTimeout(resolve, 200));
    const result = { sync, calls: window.__exec, before, after: helpers(), focused: document.activeElement ? document.activeElement.id : null, state: button.className };
    probe.remove();
    return result;
  }, selector);
}

// E-08 and E-09.
async function codeSection(E, browser, running) {
  const pair = await openPair(browser, running);
  try {
    const prism = /\/prism-components\/prism-python\.min\.js/;
    const fresh0 = pair.fresh.net.mark();
    const old0 = pair.old.net.mark();
    const first = await renderBoth(pair, "py1", PYTHON, { quiet: 400 });
    check(E, "E-08", "a Python block gives the DOM of the oracle, token classes included", first.same, first.same ? "" : tokenDiff(first.rust.loose, first.old.loose));
    const tokens = await pair.fresh.page.evaluate(() => document.querySelectorAll("#py1 span.token").length);
    check(E, "E-08", "the block is highlighted", tokens > 5, `${tokens} token spans`);
    await renderBoth(pair, "py2", `Again:\n\n${PYTHON}`, { quiet: 400 });
    const loads = [pair.fresh.net.count(prism, fresh0), pair.old.net.count(prism, old0)];
    check(E, "E-08", "prism-python.min.js loads once on each page, however many blocks there are", loads[0] === 1 && loads[1] === 1, `Rust page ${loads[0]}, old page ${loads[1]}`);
    const order = (net, mark) => net.since(mark).filter((url) => /prism/.test(url)).map((url) => url.replace(/^https?:\/\/[^/]+/, "").replace(/\?.*$/, ""));
    check(E, "E-08", "the page asks for the same Prism files in the same order", JSON.stringify(order(pair.fresh.net, fresh0)) === JSON.stringify(order(pair.old.net, old0)), JSON.stringify([order(pair.fresh.net, fresh0), order(pair.old.net, old0)]));

    // WebKit does not let a page read the clipboard back, so the text that goes in is recorded.
    const spy = () => {
      window.__written = [];
      const clip = navigator.clipboard;
      if (clip && typeof clip.writeText === "function") {
        const original = clip.writeText.bind(clip);
        clip.writeText = (text) => {
          window.__written.push(String(text));
          return original(text);
        };
      }
    };
    await Promise.all([pair.fresh.page, pair.old.page].map((page) => page.evaluate(spy)));
    const select = "#py1 .copy-button";
    // Firefox gives the clipboard back without a question to the origin that wrote it, and asks for
    // the Paste button when another origin wrote it. So each page reads the clipboard right after its
    // own copy, and not both after the second copy.
    const readClipboard = (page) => page.evaluate(() => navigator.clipboard.readText().catch(() => null));
    const rust = await copyTimeline(pair.fresh.page, select);
    const rustClipboard = await readClipboard(pair.fresh.page);
    const old = await copyTimeline(pair.old.page, select);
    const oldClipboard = await readClipboard(pair.old.page);
    const written = await Promise.all([pair.fresh.page, pair.old.page].map((page) => page.evaluate(() => window.__written)));
    check(E, "E-08", "the text handed to the clipboard is the code of the block, on both pages", written[0].length === 1 && written[0][0] === written[1][0] && written[0][0].startsWith("import os\n\ndef greet(name):"), JSON.stringify(written.map((list) => list.map((text) => text.slice(0, 24)))));
    const states = (timeline) => timeline.map((step) => step.html);
    const idleBack = (timeline) => timeline.length === 3 && timeline[2].html === timeline[0].html;
    const shownFor = (timeline) => (timeline.length === 3 ? timeline[2].at - timeline[1].at : null);
    check(E, "E-08", "the copy button shows copied and goes back to idle, as the oracle's does", JSON.stringify(states(rust)) === JSON.stringify(states(old)) && idleBack(rust), JSON.stringify({ rust: rust.map((step) => step.at), old: old.map((step) => step.at) }));
    check(E, "E-08", "the copied state lasts 2 s", shownFor(rust) !== null && Math.abs(shownFor(rust) - 2000) < 200 && Math.abs(shownFor(old) - 2000) < 200, `Rust ${shownFor(rust)} ms, old ${shownFor(old)} ms`);
    const clipboard = [rustClipboard, oldClipboard];
    check(E, "E-08", "the clipboard holds the code of the block", clipboard[0] === clipboard[1] && (clipboard[0] === null || clipboard[0].startsWith("import os")), JSON.stringify(clipboard.map((text) => (text === null ? null : text.slice(0, 20)))));

    // The browser refuses both ways to copy: the button shows the failure and goes back.
    const refuse = () => {
      Object.defineProperty(navigator, "clipboard", { configurable: true, value: { writeText: () => Promise.reject(new Error("denied")) } });
      document.execCommand = () => false;
    };
    await Promise.all([pair.fresh.page, pair.old.page].map((page) => page.evaluate(refuse)));
    const rustRefused = await copyTimeline(pair.fresh.page, "#py2 .copy-button");
    const oldRefused = await copyTimeline(pair.old.page, "#py2 .copy-button");
    const failed = (timeline) => timeline.length === 3 && /class="copy-button error"/.test(timeline[1].html) && timeline[2].html === timeline[0].html;
    check(E, "E-08", "a copy that the browser refuses shows the failure state and goes back, as the oracle's does", JSON.stringify(states(rustRefused)) === JSON.stringify(states(oldRefused)) && failed(rustRefused), JSON.stringify({ rust: rustRefused.map((step) => step.at), old: oldRefused.map((step) => step.at) }));

    // A page on plain HTTP has no Clipboard API. The old button copies through a selection and
    // `execCommand("copy")`, inside the click, because Safari honors the command only there.
    await Promise.all([pair.fresh.page, pair.old.page].map((page) => page.evaluate(noClipboard)));
    const rustSelection = await copyThroughSelection(pair.fresh.page, "#py1 .copy-button");
    const oldSelection = await copyThroughSelection(pair.old.page, "#py1 .copy-button");
    const selectionOk = (run) => run.sync === 1 && run.calls.length === 1 && run.calls[0].command === "copy" && run.calls[0].value.startsWith("import os\n\ndef greet(name):") && run.calls[0].readonly === "" && run.calls[0].position === "fixed" && run.calls[0].attached && run.after === run.before && run.focused === "focus-probe" && run.state === "copy-button copied";
    check(E, "E-08", "with no Clipboard API the code is copied through a selection inside the click, and focus comes back, as the oracle's does", JSON.stringify(rustSelection) === JSON.stringify(oldSelection) && selectionOk(rustSelection), JSON.stringify({ rust: rustSelection, old: oldSelection }).slice(0, 400));

    // E-09: an unknown language, and the names that stand for a language
    const unknown = "```nosuchlanguage\nsome code here\nmore code\n```";
    const fresh1 = pair.fresh.net.mark();
    const old1 = pair.old.net.mark();
    const odd = await renderBoth(pair, "unknown", unknown, { quiet: 300 });
    check(E, "E-09", "a block with an unknown language gives the DOM of the oracle", odd.same, odd.same ? "" : tokenDiff(odd.rust.loose, odd.old.loose));
    check(E, "E-09", "an unknown language loads no file on either page", pair.fresh.net.count(/prism-components/, fresh1) === 0 && pair.old.net.count(/prism-components/, old1) === 0, "");
    const names = ["py", "js", "ts", "sh", "yml", "html", "rs", "go", "sql", "c++", "docker", "json"];
    const mix = names.map((name) => `\`\`\`${name}\nsample ${name} text 1 + 2\n\`\`\``).join("\n\n");
    const fresh2 = pair.fresh.net.mark();
    const old2 = pair.old.net.mark();
    const aliases = await renderBoth(pair, "aliases", mix, { quiet: 500 });
    check(E, "E-09", "the names and aliases of the languages give the DOM of the oracle", aliases.same, aliases.same ? "" : tokenDiff(aliases.rust.loose, aliases.old.loose));
    const set = (net, mark) => net.since(mark).filter((url) => /prism-components/.test(url)).map((url) => url.replace(/^https?:\/\/[^/]+/, "").replace(/\?.*$/, "")).sort();
    check(E, "E-09", "the two pages load the same component files", JSON.stringify(set(pair.fresh.net, fresh2)) === JSON.stringify(set(pair.old.net, old2)), JSON.stringify([set(pair.fresh.net, fresh2), set(pair.old.net, old2)]));

    // A block of more than 12,000 characters is not highlighted.
    const big = `\`\`\`python\n${"x = 1  # a line of code\n".repeat(600)}\`\`\``;
    const huge = await renderBoth(pair, "huge", big, { quiet: 500 });
    const tokenCounts = await Promise.all([pair.fresh.page, pair.old.page].map((page) => page.evaluate(() => document.querySelectorAll("#huge span.token").length)));
    check(E, "E-09", "a block of 14,400 characters gives the DOM of the oracle and is not highlighted", huge.same && tokenCounts[0] === 0 && tokenCounts[1] === 0, JSON.stringify(tokenCounts));
    check(E, "E-09", "the Rust page logged no error or warning that the old page did not log too", extraNoise(pair).length === 0 && pair.fresh.logs.errors.length === 0, JSON.stringify([extraNoise(pair), pair.fresh.logs.errors]).slice(0, 300));
  } finally {
    await pair.close();
  }
}

// E-10, E-11 and E-12, with the cut and with the whole `mathjax-loader.js`.
async function mathSection(E, browser, running) {
  for (const trimmed of [true, false]) {
    const label = trimmed ? "cut loader" : "whole loader";
    const pair = await openPair(browser, running, { trimmed });
    try {
      const mathjax = /\/static\/js\/tex-mml-chtml\.js/;
      const fresh0 = pair.fresh.net.mark();
      const old0 = pair.old.net.mark();

      // E-11
      const plain = await renderBoth(pair, "plain", "No math here. It costs five dollars, and 5 < 6.");
      check(E, "E-11", `a prompt without math gives the DOM of the oracle and MathJax never loads (${label})`, plain.same && pair.fresh.net.count(mathjax, fresh0) === 0 && pair.old.net.count(mathjax, old0) === 0, `Rust ${pair.fresh.net.count(mathjax, fresh0)}, old ${pair.old.net.count(mathjax, old0)}`);

      // E-12
      const money = await renderBoth(pair, "money", "It costs $5 and $6 in total.");
      const loaded = [pair.fresh.net.count(mathjax, fresh0), pair.old.net.count(mathjax, old0)];
      check(E, "E-12", `"costs $5 and $6" gives the DOM of the oracle (${label})`, money.same && loaded[0] === loaded[1], `${money.same ? "" : tokenDiff(money.rust.loose, money.old.loose)} MathJax loads: Rust ${loaded[0]}, old ${loaded[1]}`);

      // E-10: two boxes in a row, so that the second waits for the load of the first
      const math = "Inline $E=mc^2$ and \\(x+1\\) then\n\n$$\\int_0^1 x\\,dx$$\n\nand \\[y^2\\] end.";
      await Promise.all([pair.fresh.page.evaluate(() => window.__s7.mk("m1") && window.__s7.mk("m2")), pair.old.page.evaluate(() => window.__s7.mk("m1") && window.__s7.mk("m2"))]);
      await call(pair.fresh.page, "description_render", "m1", math);
      await call(pair.fresh.page, "description_render", "m2", math);
      await pair.old.page.evaluate((math) => {
        renderMarkdownContent(document.getElementById("m1"), math, true);
        renderMarkdownContent(document.getElementById("m2"), math, true);
      }, math);
      await Promise.all([settleElement(pair.fresh, "m1", 1500), settleElement(pair.old, "m1", 1500), settleElement(pair.fresh, "m2", 1500), settleElement(pair.old, "m2", 1500)]);
      for (const id of ["m1", "m2"]) {
        const outcome = await read(pair, id);
        const containers = await Promise.all([pair.fresh.page, pair.old.page].map((page) => page.evaluate((id) => document.querySelectorAll(`#${id} mjx-container`).length, id)));
        check(E, "E-10", `box ${id} has the typeset output of the oracle (${label})`, outcome.same && containers[0] === 4 && containers[1] === 4, `${containers.join("/")} containers ${outcome.same ? "" : tokenDiff(outcome.rust.loose, outcome.old.loose)}`);
      }
      const loads = [pair.fresh.net.count(mathjax, fresh0), pair.old.net.count(mathjax, old0)];
      check(E, "E-10", `tex-mml-chtml.js loads once on each page (${label})`, loads[0] === 1 && loads[1] === 1, `Rust ${loads[0]}, old ${loads[1]}`);

      // The picture of the typeset text.
      const shots = await Promise.all([pair.fresh.page, pair.old.page].map((page) => page.locator("#m1").screenshot()));
      const alike = Buffer.compare(shots[0], shots[1]) === 0;
      if (!alike) {
        fs.writeFileSync(path.join(WORK, `shot-${E}-${trimmed ? "cut" : "whole"}-rust.png`), shots[0]);
        fs.writeFileSync(path.join(WORK, `shot-${E}-${trimmed ? "cut" : "whole"}-old.png`), shots[1]);
      }
      check(E, "E-10", `the typeset box looks the same on both pages (${label})`, alike, `${shots[0].length} and ${shots[1].length} bytes`);

      // More math later on the page that has MathJax already: no second load.
      await renderBoth(pair, "m3", "Later $a^2+b^2=c^2$ line.", { quiet: 1200 });
      const later = await read(pair, "m3");
      check(E, "E-10", `a later prompt with math is typeset without a second load (${label})`, later.same && pair.fresh.net.count(mathjax, fresh0) === 1 && pair.old.net.count(mathjax, old0) === 1, later.same ? "" : tokenDiff(later.rust.loose, later.old.loose));

      // The description box itself (`updateDescriptionDisplay`). The old page shows no task, and
      // hides the box, so both pages are made to show it first.
      await Promise.all([pair.fresh.page.evaluate(() => window.__s7.forceContent()), pair.old.page.evaluate(() => window.__s7.forceContent())]);
      await pair.old.page.evaluate((text) => updateDescriptionDisplay(text), "Shown at once: $z=1$ ok");
      await call(pair.fresh.page, "description_show", "Shown at once: $z=1$ ok");
      await sleep(1800);
      const description = await Promise.all([pair.fresh.page, pair.old.page].map((page) => page.evaluate(() => window.__s7.tokens("description", "loose"))));
      check(E, "E-10", `the description box gets the same typeset output (${label})`, JSON.stringify(description[0]) === JSON.stringify(description[1]) && description[0] !== null, description[0] && description[1] ? tokenDiff(description[0], description[1]) : "no box");
      check(E, "E-10", `the Rust page logged no error or warning that the old page did not log too (${label})`, extraNoise(pair).length === 0 && pair.fresh.logs.errors.length === 0, JSON.stringify([extraNoise(pair), pair.fresh.logs.errors]).slice(0, 300));
      const rustNotes = pair.fresh.logs.console.map((entry) => `${entry.type}:${entry.text}`);
      const oldNotes = pair.old.logs.console.map((entry) => `${entry.type}:${entry.text}`).filter((line) => /MathJax/.test(line));
      check(E, "E-10", `the console lines about MathJax are the same on both pages (${label})`, JSON.stringify(rustNotes.filter((line) => /MathJax/.test(line))) === JSON.stringify(oldNotes), JSON.stringify([rustNotes.filter((line) => /MathJax/.test(line)), oldNotes]).slice(0, 300));
    } finally {
      await pair.close();
    }
  }
}

const RICH = [
  "# Details",
  "",
  "A paragraph with **bold**, `code` and a [link](https://example.com).",
  "",
  "```python",
  "print('hello')",
  "```",
  "",
  "| a | b |",
  "|---|---|",
  "| 1 | 2 |",
  "",
  "- [x] done",
  "- [ ] todo",
  "",
  "![icon](/icons/icon-96.png)",
  "",
  "Math: $E=mc^2$",
].join("\n");

// `loadTaskDetails` and `updateDescriptionDisplay`.
async function detailsSection(E, browser, running) {
  const pair = await openPair(browser, running);
  try {
    const oldBoot = await pair.old.page.evaluate(() => window.__s7.tokens("description", "loose"));
    check(E, "D-detail", "the old page painted the task at its start", oldBoot && oldBoot.length > 10, `${oldBoot ? oldBoot.length : 0} tokens`);

    const tasks = await pair.fresh.page.evaluate(async () => (await (await fetch("/api/tasks")).json()).tasks);
    const id = tasks[0].task_id;
    const listed = await call(pair.fresh.page, "description_set_tasks", JSON.stringify(tasks));
    const activated = await call(pair.fresh.page, "description_set_active", id);
    check(E, "D-detail", "the list of tasks and the active task reach the Rust page", listed === true && activated === true, JSON.stringify({ listed, activated, tasks: tasks.length }));
    const mark = pair.fresh.net.mark();
    const done = await call(pair.fresh.page, "description_load", id);
    const ringNow = () => pair.fresh.page.evaluate((id) => {
      const number = document.querySelector(`.task-tab[data-task-id="${id}"] .countdown-number`);
      return number ? Number(number.textContent) : null;
    }, id);
    const ringAtLoad = await ringNow();
    await sleep(2200);
    const rustDescription = await pair.fresh.page.evaluate(() => window.__s7.tokens("description", "loose"));
    const oldPainted = await pair.old.page.evaluate(() => window.__s7.tokens("description", "loose"));
    // The old page paints the description once, at its start, and it does not paint the same prompt
    // again. In WebKit that first paint can come before its language table, and `t` then hands back
    // the key as the label of the image. The Rust page paints after its table is there. So an image
    // label of the old page that is still the key, while the table is there now, is read as the
    // label that the table gives. Nothing else is changed, and the number of such labels is shown.
    const named = await pair.old.page.evaluate(() => window.AIIA_I18N.t("page.imageEnlargeNamed", { name: "icon" }));
    const oldDescription = oldPainted && oldPainted.map((token) => token.replace('aria-label="page.imageEnlargeNamed"', `aria-label="${named}"`));
    const lateLabels = oldPainted ? oldPainted.filter((token, at) => token !== oldDescription[at]).length : 0;
    check(E, "D-detail", "the load of the details paints the description as the old page did", done === true && JSON.stringify(rustDescription) === JSON.stringify(oldDescription), rustDescription && oldDescription ? `${tokenDiff(rustDescription, oldDescription)}; ${lateLabels} labels of the old page were the key when it painted` : "no box");
    const asked = pair.fresh.net.since(mark).filter((url) => /\/api\/tasks\//.test(url)).map((url) => url.replace(/^https?:\/\/[^/]+/, ""));
    check(E, "D-detail", "the load asked for the details of the task once", asked.length === 1 && asked[0] === `/api/tasks/${id}`, JSON.stringify(asked));
    const probe = await probeLog(pair.fresh.page);
    const options = probe.filter((entry) => entry.kind === "options");
    const oldOptions = await pair.old.page.evaluate(() => [...document.querySelectorAll("#options-container .option-item label, #options-container label")].map((label) => label.textContent.trim()));
    check(E, "D-detail", "the load hands the options of the task to the option boxes", options.length >= 1 && JSON.stringify(options[options.length - 1].options) === JSON.stringify(["A", "B"]) && JSON.stringify(oldOptions.filter(Boolean).slice(0, 2)) === JSON.stringify(["A", "B"]), JSON.stringify({ options, oldOptions }).slice(0, 300));
    // The board starts the countdown of S4 when the details of the active task have arrived, so the
    // proof is the ring of the tab: it counts down while the page is open.
    const ringLater = await ringNow();
    check(E, "D-detail", "the countdown of the task runs after the load: its ring counts down", ringAtLoad !== null && ringLater !== null && ringLater < ringAtLoad, JSON.stringify({ ringAtLoad, ringLater }));

    // The same description again: nothing changes, and a task that does not exist only logs.
    const before = await pair.fresh.page.evaluate(() => window.__s7.html("description"));
    await call(pair.fresh.page, "description_load", id);
    await sleep(500);
    const after = await pair.fresh.page.evaluate(() => window.__s7.html("description"));
    check(E, "D-detail", "a second load of the same task leaves the description as it is", before === after && before.length > 0, "");
    // A task that is not the active one is stale, whatever the server answers: nothing is logged.
    const consoleMark = pair.fresh.logs.console.length;
    const oldMark = pair.old.logs.console.length;
    await call(pair.fresh.page, "description_load", "no-such-task");
    await pair.old.page.evaluate(() => loadTaskDetails("no-such-task"));
    await sleep(600);
    const failures = (logs, from) => logs.console.slice(from).filter((entry) => entry.type === "error" && /Load task details failed/.test(entry.text));
    check(E, "D-detail", "a task that is not the active one logs no failure on either page", failures(pair.fresh.logs, consoleMark).length === 0 && failures(pair.old.logs, oldMark).length === 0, "");
    // The server says no for the active task: both pages log the line and leave the description
    // alone. The answer is put in by the route of the page, so the task stays the active one on
    // both pages, in the list of the board as well as in the old script.
    const refuse = (route) => route.fulfill({ status: 404, contentType: "application/json", body: JSON.stringify({ success: false, error: "Task not found" }) });
    await pair.fresh.page.route(`**/api/tasks/${id}`, refuse);
    await pair.old.page.route(`**/api/tasks/${id}`, refuse);
    const kept = await pair.fresh.page.evaluate(() => window.__s7.html("description"));
    await call(pair.fresh.page, "description_load", id);
    await pair.old.page.evaluate((id) => loadTaskDetails(id), id);
    await sleep(600);
    const lines = (logs, from) => failures(logs, from).map((entry) => entry.text.replace(/\s+/g, " ").slice(0, 120));
    const rustLines = lines(pair.fresh.logs, consoleMark);
    const oldLines = lines(pair.old.logs, oldMark);
    check(E, "D-detail", "the active task that the server refuses logs the line of the old page, once", rustLines.length === 1 && oldLines.length === 1 && rustLines[0].startsWith("Load task details failed:") && rustLines[0] === oldLines[0], JSON.stringify({ rustLines, oldLines }));
    check(E, "D-detail", "the failed load leaves the description as it was", kept === (await pair.fresh.page.evaluate(() => window.__s7.html("description"))), "");
    await pair.fresh.page.unroute(`**/api/tasks/${id}`, refuse);
    await pair.old.page.unroute(`**/api/tasks/${id}`, refuse);

    // `updateDescriptionDisplay` twice with the same prompt: the second does nothing.
    await call(pair.fresh.page, "description_show", "Same prompt");
    const once = await pair.fresh.page.evaluate(() => window.__s7.html("description"));
    await pair.fresh.page.evaluate(() => {
      document.getElementById("description").firstChild.setAttribute("data-mark", "1");
    });
    await call(pair.fresh.page, "description_show", "Same prompt");
    const twice = await pair.fresh.page.evaluate(() => window.__s7.html("description"));
    check(E, "D-detail", "the same prompt twice paints once", once.includes("Same prompt") && twice.includes('data-mark="1"'), twice.slice(0, 120));
    check(E, "D-detail", "the Rust page logged no error or warning besides the missing task", pair.fresh.logs.errors.length === 0 && noise(pair.fresh.logs).every((entry) => /Load task details failed|404|Failed to load resource/.test(entry.text)), JSON.stringify(noise(pair.fresh.logs)).slice(0, 300));
  } finally {
    await pair.close();
  }
}

// What the description holds on to, and what the teardown lets go.
async function guardsSection(E, browser, running) {
  const pair = await openPair(browser, running);
  try {
    const held = () => call(pair.fresh.page, "description_held");
    const start = await held();
    // Thirty paints of one box with a code block and a picture each. The old ones go.
    const png = "data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNkYPhfDwAChwGA60e6kgAAAABJRU5ErkJggg==";
    await pair.fresh.page.evaluate((id) => window.__s7.mk(id), "g");
    for (let round = 0; round < 30; round += 1) {
      await call(pair.fresh.page, "description_render", "g", `Round ${round}\n\n\`\`\`text\nline ${round}\n\`\`\`\n\n![p](${png})`);
      await pair.fresh.page.evaluate(() => window.__s7.frames());
      await sleep(30);
    }
    await sleep(300);
    const busy = await held();
    check(E, "guards", "at the start the description holds the two hooks in Prism and nothing else", JSON.stringify(start) === "[0,0,0,2,0]", JSON.stringify(start));
    check(E, "guards", "thirty paints leave at most one button and one picture held", busy[0] <= 2 && busy[1] <= 2 && busy[4] === 0, JSON.stringify(busy));
    check(E, "guards", "the hooks are in Prism, once", busy[3] === 2, JSON.stringify(busy));

    // A paint that waits for its frame and a teardown right after: nothing paints.
    await pair.fresh.page.evaluate((id) => window.__s7.mk(id), "late");
    const outcome = await pair.fresh.page.evaluate(
      async ({ appUrl }) => {
        const glue = await import(appUrl);
        glue.description_render("late", "Will not be shown");
        const waiting = glue.description_held()[4];
        glue.teardown();
        await new Promise((resolve) => setTimeout(resolve, 400));
        return {
          waiting,
          painted: document.getElementById("late").childNodes.length,
          held: [...glue.description_held()],
          renders: glue.description_render("late", "again"),
          shows: glue.description_show("again"),
          plugin: window.Prism && window.Prism.plugins ? Object.keys(window.Prism.plugins).includes("aiiaCodeHighlight") : null,
        };
      },
      { appUrl: APP_URL },
    );
    check(E, "guards", "a paint waits for its frame as one held frame", outcome.waiting === 1, JSON.stringify(outcome));
    check(E, "guards", "the teardown cancels the frame that waits", outcome.painted === 0, JSON.stringify(outcome));
    check(E, "guards", "after the teardown nothing is held and the exports refuse", JSON.stringify(outcome.held) === "[0,0,0,0,0]" && outcome.renders === false && outcome.shows === false, JSON.stringify(outcome));
    check(E, "guards", "after the teardown the plugin is out of Prism", outcome.plugin === false, JSON.stringify(outcome));
    const buttonsAfter = await pair.fresh.page.evaluate(() => document.querySelectorAll("#g .copy-button").length);
    await pair.fresh.page.click("#g .copy-button").catch(() => {});
    check(E, "guards", "a button left on the page does nothing after the teardown", buttonsAfter >= 1 && pair.fresh.logs.errors.length === 0, JSON.stringify(pair.fresh.logs.errors).slice(0, 200));
  } finally {
    await pair.close();
  }
}

const SECTIONS = ["corpus", "security", "zoom", "shapes", "code", "math", "details", "guards"];

async function main() {
  fs.mkdirSync(WORK, { recursive: true });
  const wanted = (name) => !ONLY || ONLY.split(",").includes(name);
  const plain = await startRenderSite({ work: path.join(WORK, "plain"), prompt: "# Hello" });
  const task = { task_id: "rich-1", prompt: RICH, predefined_options: ["A", "B"], predefined_options_defaults: [true, false], auto_resubmit_timeout: 240, feedback_placeholder: "Say it" };
  const rich = wanted("details") ? await startRenderSite({ work: path.join(WORK, "rich"), prompt: "# Hello", task }) : null;
  try {
    for (const E of ENGINES) {
      const browser = await playwright[E].launch();
      try {
        const run = async (name, body) => {
          if (!wanted(name)) return;
          try {
            await body();
          } catch (error) {
            const first = String((error && error.stack) || error).split("\n").slice(0, 3).join(" | ");
            check(E, `S7-${name}`, `the section ${name} ran to its end`, false, first);
          }
        };
        const shared = { pair: null };
        if (["corpus", "security", "zoom", "shapes"].some(wanted)) shared.pair = await openPair(browser, plain);
        try {
          await run("corpus", () => corpusSection(E, shared));
          await run("security", () => securitySection(E, shared));
          await run("zoom", () => zoomSection(E, shared));
          await run("shapes", () => shapesSection(E, shared));
        } finally {
          if (shared.pair) await shared.pair.close();
        }
        await run("code", () => codeSection(E, browser, plain));
        await run("math", () => mathSection(E, browser, plain));
        await run("details", () => detailsSection(E, browser, rich));
        await run("guards", () => guardsSection(E, browser, plain));
      } finally {
        await browser.close();
      }
    }
  } finally {
    plain.stop();
    if (rich) rich.stop();
  }
  const failed = results.filter((item) => !item.pass);
  fs.writeFileSync(OUT, JSON.stringify({ version: VERSION, results }, null, 2));
  console.log(`\n${results.length - failed.length} of ${results.length} checks pass. Report: ${OUT}`);
  if (failed.length) process.exitCode = 1;
}

main().catch((error) => {
  console.error(error);
  process.exit(1);
});
