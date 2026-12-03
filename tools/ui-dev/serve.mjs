#!/usr/bin/env node
// Dev server for the Rust page. It starts the Python oracle and a proxy in front of it. The proxy
// serves the page with the WebAssembly loader and passes the API through.
//
// Usage:
//   node tools/ui-dev/serve.mjs [--lang auto|en|zh-CN|zh-TW] [--work DIR]
//                               [--prompt TEXT] [--options "A|||B"]
//
// It prints two addresses: the page with the Rust code, and the oracle itself with the old
// scripts. Stop it with Ctrl-C. Read `README.md` in this folder for the setup.

import path from "node:path";

import { skipWithoutOracle, startSite } from "./lib.mjs";

// The old page and the API come from the Python oracle. Without it the script says so and exits with status 0.
skipWithoutOracle();

const args = process.argv.slice(2);
const option = (name, fallback) => {
  const at = args.indexOf(`--${name}`);
  return at >= 0 ? args[at + 1] : fallback;
};

const work = option("work", "/private/tmp/aiia-ui-dev");
const lang = option("lang", "auto");
const prompt = option("prompt", "# Hello");
const options = option("options", "A|||B");

const running = await startSite({ work: path.resolve(work), lang, prompt, options });
console.log(`Rust page (build ${running.version}): ${running.site.base}/`);
console.log(`old page (old scripts):          ${running.oracle.base}/`);
console.log(`state of the oracle:             ${running.oracle.state}`);
console.log("Stop with Ctrl-C.");

const stop = () => {
  running.stop();
  process.exit(0);
};
process.on("SIGINT", stop);
process.on("SIGTERM", stop);
await new Promise(() => {});
