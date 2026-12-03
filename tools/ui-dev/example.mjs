#!/usr/bin/env node
// A model for the browser test of a page slice. Copy it to `tools/browser/<slice>.mjs` and replace
// the body of `main`. It opens the Rust page and the old page in each engine, checks that the
// Rust page starts without console noise, and shows how to hold back an answer and how to read
// what the page asked for.
//
// Usage:
//   node tools/ui-dev/example.mjs [--engine chromium|webkit|chromium,webkit]

import path from "node:path";

import { loadPlaywright, openPage, skipWithoutOracle, sleep, startSite } from "./lib.mjs";

// The old page and the API come from the Python oracle. Without it the script says so and exits with status 0.
skipWithoutOracle();

const args = process.argv.slice(2);
const at = args.indexOf("--engine");
const engines = (at >= 0 ? args[at + 1] : "chromium,webkit").split(",");

const results = [];
const check = (engine, row, name, pass, detail = "") => {
  results.push({ engine, row, name, pass: Boolean(pass), detail });
  console.log(`[${engine}] ${row} ${pass ? "pass" : "FAIL"}  ${name}${detail ? `  (${detail})` : ""}`);
};

async function main() {
  const playwright = loadPlaywright();
  const running = await startSite({ work: path.resolve("/private/tmp/aiia-ui-example"), lang: "en" });
  try {
    for (const engineName of engines) {
      const browser = await playwright[engineName].launch();
      const context = await browser.newContext({ viewport: { width: 1280, height: 900 }, locale: "en-US" });
      try {
        // The Rust page. `openPage` waits for the console line `[aiia] started`.
        const mark = running.site.state.log.length;
        const { page, logs } = await openPage(context, `${running.site.base}/`);
        await sleep(500);
        const noise = logs.console.filter((entry) => ["error", "warning"].includes(entry.type));
        check(engineName, "example", "the Rust page starts without console noise", noise.length === 0 && logs.errors.length === 0, JSON.stringify(noise));

        // What the page asked for: `state.log` lists every request that reached the proxy.
        const asked = running.site.state.log.slice(mark).map((request) => request.path);
        check(engineName, "example", "the page asked for the WebAssembly files", asked.includes("/static/js/wasm/app_bg.wasm"));

        // A held answer: the request waits at the proxy until `release()`.
        const release = running.site.hold("/api/tasks");
        await page.evaluate(() => {
          window.__held = fetch("/api/tasks").then((response) => response.status);
        });
        await sleep(300);
        const before = await page.evaluate(() => Promise.race([window.__held, new Promise((resolve) => setTimeout(() => resolve("waiting"), 100))]));
        release();
        const after = await page.evaluate(() => window.__held);
        check(engineName, "example", "a held answer arrives after the release", before === "waiting" && after === 200, `${before} then ${after}`);

        // The old page: the same oracle, with the old scripts. Compare what a row of the
        // parity checklist names.
        const old = await context.newPage();
        await old.goto(`${running.oracle.base}/`, { waitUntil: "load" });
        check(engineName, "example", "both pages have the same title", (await old.title()) === (await page.title()));
      } finally {
        await context.close();
        await browser.close();
      }
    }
  } finally {
    running.stop();
  }
  const failed = results.filter((item) => !item.pass);
  console.log(`\n${results.length - failed.length} of ${results.length} checks pass.`);
  if (failed.length) process.exitCode = 1;
}

main().catch((error) => {
  console.error(error);
  process.exit(1);
});
