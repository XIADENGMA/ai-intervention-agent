// Row K-03: the bytes of the first load and the time of DOMContentLoaded of both pages, in
// Chromium, ten cold loads each. A load is cold when its browser context is new, which has an empty
// cache. The two pages load by turns, so that a change in the load of the machine hits both.
//
// The numbers are reported and nothing is tuned. The rule of the checklist is that the new page's
// DOMContentLoaded stays at or under twice the old page's 217 ms.

import { sleep } from "../../ui-dev/lib.mjs";

export const BASELINE_DCL_MS = 217;
export const LOADS = 10;

const median = (values) => {
  const sorted = [...values].sort((a, b) => a - b);
  const mid = sorted.length >> 1;
  return sorted.length % 2 ? sorted[mid] : (sorted[mid - 1] + sorted[mid]) / 2;
};

// One cold load: DOMContentLoaded in ms from the start of the navigation, and the bytes that came
// over the wire until the network was quiet (the event stream is left out, it never ends).
async function oneLoad(browser, base) {
  const context = await browser.newContext({ viewport: { width: 1280, height: 900 }, serviceWorkers: "block" });
  try {
    const page = await context.newPage();
    await page.goto(`${base}/`, { waitUntil: "load", timeout: 30000 });
    // The lazy scripts and the WebAssembly start after the load event. Wait for a quiet network.
    let last = -1;
    let still = 0;
    for (let attempt = 0; attempt < 60 && still < 4; attempt += 1) {
      await sleep(250);
      const count = await page.evaluate(() => performance.getEntriesByType("resource").length);
      still = count === last ? still + 1 : 0;
      last = count;
    }
    return await page.evaluate(() => {
      const nav = performance.getEntriesByType("navigation")[0];
      const resources = performance.getEntriesByType("resource").filter((entry) => !/\/api\/events(\?|$)/.test(entry.name));
      const sum = (key) => resources.reduce((total, entry) => total + (entry[key] || 0), nav[key] || 0);
      return {
        dcl: nav.domContentLoadedEventEnd,
        load: nav.loadEventEnd,
        wire: sum("transferSize"),
        encoded: sum("encodedBodySize"),
        decoded: sum("decodedBodySize"),
        requests: resources.length + 1,
      };
    });
  } finally {
    await context.close();
  }
}

// `targets` is { old: base, new: base }. Returns the loads and the summary of each page.
export async function measure(browser, targets, loads = LOADS) {
  const runs = { old: [], new: [] };
  // The first load of a page also warms the server (the Python import, the first compression), so
  // one load of each goes unmeasured.
  for (const kind of ["old", "new"]) await oneLoad(browser, targets[kind]);
  for (let at = 0; at < loads; at += 1) {
    for (const kind of ["old", "new"]) runs[kind].push(await oneLoad(browser, targets[kind]));
  }
  const summary = {};
  for (const kind of ["old", "new"]) {
    const list = runs[kind];
    const pick = (key) => list.map((entry) => entry[key]);
    summary[kind] = {
      loads: list.length,
      dclMedian: median(pick("dcl")),
      dclWorst: Math.max(...pick("dcl")),
      loadMedian: median(pick("load")),
      wireMedian: median(pick("wire")),
      wireWorst: Math.max(...pick("wire")),
      encodedMedian: median(pick("encoded")),
      encodedWorst: Math.max(...pick("encoded")),
      decodedMedian: median(pick("decoded")),
      requests: list[0].requests,
    };
  }
  const limit = 2 * BASELINE_DCL_MS;
  summary.rule = {
    limitMs: limit,
    newMedianOk: summary.new.dclMedian <= limit,
    newWorstOk: summary.new.dclWorst <= limit,
    ratioMedianToBaseline: summary.new.dclMedian / BASELINE_DCL_MS,
    // The old page is measured in the same run, so that a loaded machine shows in both numbers.
    ratioMedianToOld: summary.new.dclMedian / summary.old.dclMedian,
  };
  return { runs, summary };
}

export function formatPerf(summary) {
  const line = (name, s) =>
    `${name.padEnd(4)} dcl median ${s.dclMedian.toFixed(0)} ms, worst ${s.dclWorst.toFixed(0)} ms, load median ${s.loadMedian.toFixed(0)} ms, wire ${Math.round(s.wireMedian)} bytes (worst ${s.wireWorst}), body ${Math.round(s.encodedMedian)} bytes (worst ${s.encodedWorst}), decoded ${Math.round(s.decodedMedian)} bytes, ${s.requests} requests`;
  const rule = summary.rule;
  return [
    line("old", summary.old),
    line("new", summary.new),
    `rule: new DOMContentLoaded <= ${rule.limitMs} ms (2 x ${BASELINE_DCL_MS}): median ${rule.newMedianOk ? "ok" : "FAIL"}, worst ${rule.newWorstOk ? "ok" : "over"}; median is ${rule.ratioMedianToBaseline.toFixed(2)} x the baseline of ${BASELINE_DCL_MS} ms and ${rule.ratioMedianToOld.toFixed(2)} x the old page of this run`,
  ].join("\n");
}
