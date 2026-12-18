#!/usr/bin/env node
// Browser test of the pages that the server sends itself, in Chromium and WebKit: the offline page
// (J-01), the sign-in page of the token wall (J-02) and the not-found page (J-03). The old page is
// the Python oracle, the new one is the Rust server, and both are real servers in a real browser.
//
// What it does:
//   1. Starts the oracle and the Rust binary on `0.0.0.0` with the same access token (the config
//      of `contract/scenarios/webcore_wall.json`). A client that carries `X-Forwarded-For` with a
//      public address is outside, so the wall asks it for the token. A client without it comes
//      from this computer and passes.
//   2. In each engine and language (en, zh-CN, zh-TW) it opens the same URL on both servers and
//      compares the status, the content type, the markup the server sent, the markup after the
//      scripts ran, the visible text, `lang`, `dir` and the title.
//        J-01  `/offline.html`, with `aiia-page-language` stored and without it. The page has a new
//              look since 2.0.1 (no card, an animation on a canvas in the place of the Wi-Fi icon), so J-01 does not
//              compare its markup or the text of its body: it compares the words of the heading and
//              of the button, and the rest (status, headers, `lang`, `dir`, title, console).
//        J-03  an unknown path, as a browser asks for it (`Accept: text/html`).
//        J-02  `/` from outside: the sign-in page, then wrong tokens one after another until the
//              server answers 429 with `Retry-After`. Each answer, the text of the page after it
//              and the state of the button are compared, and the wait text must say the seconds
//              of `Retry-After`.
//   3. Records every check in a report, with the engine, the row and the difference for a failure.
//
// Prerequisites:
//   - `cargo xtask build-ui`, and then `cargo build -p ai-intervention-agent`, so that the binary
//     holds the build of the page. The binary is `AIIA_RUST_BINARY`, `--binary`, or the debug
//     binary of `CARGO_TARGET_DIR`.
//   - `npm i playwright@1.64.0` in `PLAYWRIGHT_DIR` (default `/private/tmp/aiia-pw`).
//   - `AIIA_ORACLE_PYTHON` names the Python that can import the baseline.
//
// Usage:
//   node tools/browser/s12_pages.mjs [--engine chromium,webkit] [--binary PATH] [--out FILE]

import fs from "node:fs";
import path from "node:path";

import { loadPlaywright, onConsole, rustBinary, skipWithoutOracle, sleep, startOracle, startRust } from "../ui-dev/lib.mjs";

// The Python oracle is the backend of this script or its reference. Without it the script says so
// and exits with status 0.
skipWithoutOracle();

const WORK = process.env.AIIA_BROWSER_WORK || "/private/tmp/aiia-s12-browser";

const args = process.argv.slice(2);
const option = (name, fallback) => {
  const at = args.indexOf(`--${name}`);
  return at >= 0 ? args[at + 1] : fallback;
};
const ENGINES = option("engine", "chromium,webkit").split(",");
const BINARY = option("binary", rustBinary());
const OUT = option("out", path.join(WORK, "report.json"));
const LANGS = ["en", "zh-CN", "zh-TW"];
const TOKEN = "contract-token-0123456789";

const results = [];
function check(engine, row, name, pass, detail = "") {
  results.push({ engine, row, name, pass: Boolean(pass), detail });
  console.log(`[${engine}] ${row} ${pass ? "pass" : "FAIL"}  ${name}${detail ? `  (${detail})` : ""}`);
}

// The sign-in page says these. They are the words of the template, so a page that says anything
// else is wrong even when both servers agree.
const WORDS = {
  en: { wrong: "That token is not right.", tooMany: (n) => `Too many tries. Wait ${n} seconds, then try again.` },
  "zh-CN": { wrong: "令牌不对。", tooMany: (n) => `试得太频繁了。请等 ${n} 秒再试。` },
  "zh-TW": { wrong: "權杖不對。", tooMany: (n) => `試得太頻繁了。請等 ${n} 秒再試。` },
};

// The two servers hold another nonce and another port. Nothing else may differ.
const normal = (text) =>
  String(text)
    .replace(/nonce="[^"]*"/g, 'nonce="N"')
    .replace(/127\.0\.0\.1:\d+/g, "127.0.0.1:PORT")
    .replace(/\s+/g, " ")
    .trim();

const firstDiff = (a, b) => {
  const left = String(a);
  const right = String(b);
  let at = 0;
  while (at < left.length && at < right.length && left[at] === right[at]) at += 1;
  return `at ${at}: ${JSON.stringify(left.slice(Math.max(0, at - 30), at + 70))} against ${JSON.stringify(right.slice(Math.max(0, at - 30), at + 70))}`;
};

// What a page is after it has loaded: what the server sent and what the scripts made of it.
async function visit(browser, base, { locale, stored, headers = {} }, target) {
  const context = await browser.newContext({ viewport: { width: 1280, height: 900 }, locale, extraHTTPHeaders: headers });
  try {
    if (stored) await context.addInitScript((value) => localStorage.setItem("aiia-page-language", value), stored);
    const page = await context.newPage();
    const logs = [];
    onConsole(page, (entry) => {
      if (["error", "warning"].includes(entry.type)) logs.push(`${entry.type}: ${entry.text}`);
    });
    page.on("pageerror", (error) => logs.push(`pageerror: ${error}`));
    const response = await page.goto(new URL(target, base).toString(), { waitUntil: "load" });
    await sleep(300);
    const sent = await response.text();
    const seen = await page.evaluate(() => ({
      outer: document.documentElement.outerHTML,
      text: document.body ? document.body.innerText : "",
      lang: document.documentElement.lang,
      dir: document.documentElement.dir,
      title: document.title,
      // The words of the pages that have a heading and a button (the offline page has both).
      words: [document.querySelector("h1"), document.querySelector("button")].map((element) => (element ? element.textContent.trim() : null)),
    }));
    return { status: response.status(), type: response.headers()["content-type"], cache: response.headers()["cache-control"], sent, ...seen, logs };
  } finally {
    await context.close();
  }
}

// Two visits are the same page when every fact of the page is the same. A page that changed on
// purpose passes `markup: false`: the markup and the text of the whole body are not compared, and
// the words of the heading and of the button are (what a person reads has to stay the same).
function compare(engine, row, label, old, fresh, { markup = true } = {}) {
  check(engine, row, `${label}: same status and content type`, old.status === fresh.status && old.type === fresh.type, `${old.status} ${old.type} | ${fresh.status} ${fresh.type}`);
  check(engine, row, `${label}: same Cache-Control`, old.cache === fresh.cache, `${old.cache} | ${fresh.cache}`);
  if (markup) {
    const sent = normal(old.sent) === normal(fresh.sent);
    check(engine, row, `${label}: same markup as the server sent it`, sent, sent ? `${old.sent.length} characters` : firstDiff(normal(old.sent), normal(fresh.sent)));
    const outer = normal(old.outer) === normal(fresh.outer);
    check(engine, row, `${label}: same markup after the scripts ran`, outer, outer ? "" : firstDiff(normal(old.outer), normal(fresh.outer)));
    check(engine, row, `${label}: same visible text`, normal(old.text) === normal(fresh.text), normal(old.text) === normal(fresh.text) ? JSON.stringify(fresh.text.slice(0, 80)) : firstDiff(normal(old.text), normal(fresh.text)));
  } else {
    check(engine, row, `${label}: same words in the heading and the button`, JSON.stringify(old.words) === JSON.stringify(fresh.words), `${JSON.stringify(old.words)} | ${JSON.stringify(fresh.words)}`);
  }
  check(engine, row, `${label}: same lang, dir and title`, old.lang === fresh.lang && old.dir === fresh.dir && old.title === fresh.title, `${old.lang}/${old.dir}/${old.title} | ${fresh.lang}/${fresh.dir}/${fresh.title}`);
  // The browser prints a line for a 404 document, and the Rust page may print what the old page
  // prints. The line names the reason phrase of the status line: Werkzeug sends `NOT FOUND` and the
  // Rust server sends `Not Found`. No script of the pages reads a reason phrase (`statusText` is
  // read only by the service worker, for an answer that it makes itself), and HTTP/2 has none, so
  // the lines are compared with the phrase in lower case. This is an allowed difference.
  const phrase = (lines) => lines.map((line) => line.replace(/(status of \d+ \()([^)]*)\)/, (_all, head, reason) => `${head}${reason.toLowerCase()})`));
  check(engine, row, `${label}: the Rust page prints no console error, warning or page error that the old page does not`, JSON.stringify(phrase(fresh.logs)) === JSON.stringify(phrase(old.logs)), `old ${JSON.stringify(old.logs)}, new ${JSON.stringify(fresh.logs)}`);
}

// The wall: wrong tokens one after another, as a person types them, until the 429.
async function attempts(browser, base, { locale, address }) {
  const context = await browser.newContext({ viewport: { width: 1280, height: 900 }, locale, extraHTTPHeaders: { "X-Forwarded-For": address } });
  try {
    const page = await context.newPage();
    const answers = [];
    page.on("response", (response) => {
      if (new URL(response.url()).pathname === "/api/session") {
        answers.push({ status: response.status(), retryAfter: response.headers()["retry-after"] || null, type: response.headers()["content-type"] });
      }
    });
    const response = await page.goto(new URL("/", base).toString(), { waitUntil: "load" });
    await sleep(300);
    const first = {
      status: response.status(),
      type: response.headers()["content-type"],
      cache: response.headers()["cache-control"],
      authenticate: response.headers()["www-authenticate"] || null,
      sent: await response.text(),
      ...(await page.evaluate(() => ({
        outer: document.documentElement.outerHTML,
        text: document.body.innerText,
        lang: document.documentElement.lang,
        dir: document.documentElement.dir,
        title: document.title,
      }))),
      logs: [],
    };
    const steps = [];
    // A page without the form is a failure that the checks below report. The wait would only hide it.
    const hasForm = (await page.$("#token")) !== null;
    for (let attempt = 0; hasForm && attempt < 14; attempt += 1) {
      const before = answers.length;
      await page.fill("#token", `wrong-token-${attempt}`);
      await page.click("#submit");
      for (let wait = 0; wait < 100 && answers.length === before; wait += 1) await sleep(50);
      await sleep(150);
      const state = await page.evaluate(() => ({
        status: document.getElementById("status").textContent,
        statusClass: document.getElementById("status").className,
        disabled: document.getElementById("submit").disabled,
        submit: document.getElementById("submit").textContent,
        tokenDisabled: document.getElementById("token").disabled,
      }));
      steps.push({ answer: answers[answers.length - 1] || null, ...state });
      if (answers[answers.length - 1] && answers[answers.length - 1].status === 429) break;
    }
    return { first, steps };
  } finally {
    await context.close();
  }
}

async function checkLanguage(engine, browser, oracle, rust, lang, index) {
  const locale = lang;
  // J-01. The page follows the language that the main page stored, and the browser without it.
  for (const stored of [lang, null]) {
    const label = `${lang} offline page, ${stored ? "stored language" : "browser language"}`;
    const old = await visit(browser, oracle.base, { locale, stored }, "/offline.html");
    const fresh = await visit(browser, rust.base, { locale, stored }, "/offline.html");
    compare(engine, "J-01", label, old, fresh, { markup: false });
    check(engine, "J-01", `${label}: the page says ${lang}`, fresh.lang === lang, fresh.lang);
  }
  // J-01 again with a stored language that differs from the browser: the stored one wins.
  const other = lang === "en" ? "zh-CN" : "en";
  const oldOther = await visit(browser, oracle.base, { locale, stored: other }, "/offline.html");
  const freshOther = await visit(browser, rust.base, { locale, stored: other }, "/offline.html");
  compare(engine, "J-01", `${lang} browser, ${other} stored: offline page`, oldOther, freshOther, { markup: false });
  check(engine, "J-01", `${lang} browser, ${other} stored: the stored language wins`, freshOther.lang === other, freshOther.lang);

  // J-03. A browser asks for HTML, so the answer is the not-found page.
  const oldMissing = await visit(browser, oracle.base, { locale }, "/no-such-page");
  const freshMissing = await visit(browser, rust.base, { locale }, "/no-such-page");
  compare(engine, "J-03", `${lang} not-found page`, oldMissing, freshMissing);
  check(engine, "J-03", `${lang} not-found page: the answer is a 404 page of HTML`, freshMissing.status === 404 && /text\/html/.test(freshMissing.type || ""), `${freshMissing.status} ${freshMissing.type}`);

  // J-02. The same visitor address on both servers, a private one, as the contract scenarios use:
  // the access list refuses a public address before the wall is asked. Each language has its own, so
  // no run inherits the failures of another.
  const address = `10.20.0.${10 + index}`;
  const old = await attempts(browser, oracle.base, { locale, address });
  const fresh = await attempts(browser, rust.base, { locale, address });
  compare(engine, "J-02", `${lang} sign-in page`, old.first, fresh.first);
  check(engine, "J-02", `${lang} sign-in page: a 401 with WWW-Authenticate, not cached`, fresh.first.status === 401 && Boolean(fresh.first.authenticate) && /no-store/.test(fresh.first.cache || ""), `${fresh.first.status} ${fresh.first.authenticate} ${fresh.first.cache}`);
  check(engine, "J-02", `${lang} sign-in page: same WWW-Authenticate`, old.first.authenticate === fresh.first.authenticate, `${old.first.authenticate} | ${fresh.first.authenticate}`);
  check(engine, "J-02", `${lang} sign-in page: the page says ${lang}`, fresh.first.lang === lang, fresh.first.lang);

  const statuses = (run) => run.steps.map((step) => step.answer && step.answer.status);
  check(engine, "J-02", `${lang} wrong tokens: the same answers in the same order`, JSON.stringify(statuses(old)) === JSON.stringify(statuses(fresh)), `${JSON.stringify(statuses(old))} | ${JSON.stringify(statuses(fresh))}`);
  const lastNew = fresh.steps[fresh.steps.length - 1];
  const lastOld = old.steps[old.steps.length - 1];
  check(engine, "J-02", `${lang} wrong tokens: the run ends in a 429`, Boolean(lastNew && lastNew.answer && lastNew.answer.status === 429) && Boolean(lastOld && lastOld.answer && lastOld.answer.status === 429), `${lastOld && lastOld.answer && lastOld.answer.status} | ${lastNew && lastNew.answer && lastNew.answer.status}`);
  const firstWrong = fresh.steps[0];
  check(engine, "J-02", `${lang} wrong token: the page says that the token is not right`, firstWrong && firstWrong.answer && firstWrong.answer.status === 401 && firstWrong.status === WORDS[lang].wrong, JSON.stringify(firstWrong));
  check(engine, "J-02", `${lang} wrong token: the answer is JSON`, fresh.steps.slice(0, -1).every((step) => /application\/json/.test((step.answer && step.answer.type) || "")) && fresh.steps.length > 1, JSON.stringify(fresh.steps.map((step) => step.answer && step.answer.type)));
  // The seconds depend on the clock of each server, so the texts are compared with the digits
  // masked, and the wait text must say the seconds of its own Retry-After.
  const mask = (text) => String(text).replace(/\d+/g, "N");
  const view = (run) => run.steps.map((step) => ({ status: mask(step.status), statusClass: step.statusClass, disabled: step.disabled, submit: step.submit, tokenDisabled: step.tokenDisabled }));
  check(engine, "J-02", `${lang} wrong tokens: the same text, class and button state after each answer`, JSON.stringify(view(old)) === JSON.stringify(view(fresh)), firstDiff(JSON.stringify(view(old)), JSON.stringify(view(fresh))));
  for (const [kind, run] of [["old", old], ["new", fresh]]) {
    const end = run.steps[run.steps.length - 1];
    const seconds = end && end.answer ? Number(end.answer.retryAfter) : NaN;
    check(engine, "J-02", `${lang} ${kind}: the 429 has a Retry-After of 1 to 60 seconds`, Number.isInteger(seconds) && seconds >= 1 && seconds <= 60, String(end && end.answer && end.answer.retryAfter));
    check(engine, "J-02", `${lang} ${kind}: the wait text says the seconds of Retry-After`, Number.isInteger(seconds) && end.status === WORDS[lang].tooMany(seconds), JSON.stringify({ status: end && end.status, seconds }));
  }
}

async function main() {
  fs.mkdirSync(WORK, { recursive: true });
  const playwright = loadPlaywright();
  // The server needs a token and an address beyond this computer to ask for one. mDNS stays off,
  // as in the contract scenarios, so that nothing is announced on the network.
  const edit = (text) =>
    text
      .replace(/^api_token = ".*"$/m, `api_token = "${TOKEN}"`)
      .replace(/(^\[mdns\][\s\S]*?^enabled = )"auto"/m, "$1false");
  const oracle = await startOracle({ work: path.join(WORK, "oracle"), host: "0.0.0.0", edit });
  let rust = null;
  try {
    rust = await startRust({ work: path.join(WORK, "rust"), binary: BINARY, host: "0.0.0.0", edit });
    console.log(`binary ${BINARY}, oracle ${oracle.base}, Rust server ${rust.base}`);
    for (const engine of ENGINES) {
      const browser = await playwright[engine].launch();
      try {
        for (const [index, lang] of LANGS.entries()) {
          // The visitor address is keyed by engine as well, so a second engine starts clean.
          await checkLanguage(engine, browser, oracle, rust, lang, index + (engine === ENGINES[0] ? 0 : 10));
        }
      } finally {
        await browser.close();
      }
    }
  } finally {
    oracle.stop();
    if (rust) rust.stop();
  }
  fs.writeFileSync(OUT, JSON.stringify({ results }, null, 2));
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
