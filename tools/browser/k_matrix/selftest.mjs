// Checks of the matrix tool itself: the PNG reader, the pixel rule, the DOM reduction and the diff
// of two DOMs. It starts no server. The DOM part uses one Chromium page with a small document, so
// it needs Playwright (see tools/ui-dev/README.md). Run: node tools/browser/k_matrix/selftest.mjs

import assert from "node:assert/strict";
import zlib from "node:zlib";
import { loadPlaywright } from "../../ui-dev/lib.mjs";
import { diffSnapshots, diffTrees, pageSnapshot } from "./dom.mjs";
import { logLines } from "./harness.mjs";
import { comparePixels, decodePng, diffPicture, encodePng, failsRule } from "./png.mjs";

const results = [];
async function check(name, work) {
  try {
    await work();
    results.push({ name, pass: true });
    console.log(`pass  ${name}`);
  } catch (error) {
    results.push({ name, pass: false });
    console.log(`FAIL  ${name}  (${String(error.message).split("\n")[0]})`);
  }
}

// A picture of one colour, RGBA.
function flat(width, height, [r, g, b, a = 255]) {
  const data = new Uint8Array(width * height * 4);
  for (let i = 0; i < width * height; i += 1) data.set([r, g, b, a], i * 4);
  return { width, height, data };
}

// A PNG written by hand with the given filter on every row, so that the reader meets each filter.
function pngWithFilter(width, height, channels, color, filter, plain) {
  const row = width * channels;
  const raw = Buffer.alloc((row + 1) * height);
  const paeth = (a, b, c) => {
    const p = a + b - c;
    const pa = Math.abs(p - a);
    const pb = Math.abs(p - b);
    const pc = Math.abs(p - c);
    return pa <= pb && pa <= pc ? a : pb <= pc ? b : c;
  };
  for (let y = 0; y < height; y += 1) {
    raw[y * (row + 1)] = filter;
    for (let x = 0; x < row; x += 1) {
      const here = plain[y * row + x];
      const left = x >= channels ? plain[y * row + x - channels] : 0;
      const up = y > 0 ? plain[(y - 1) * row + x] : 0;
      const upLeft = y > 0 && x >= channels ? plain[(y - 1) * row + x - channels] : 0;
      const predicted = [0, left, up, (left + up) >> 1, paeth(left, up, upLeft)][filter];
      raw[y * (row + 1) + 1 + x] = (here - predicted) & 0xff;
    }
  }
  const chunk = (type, body) => {
    const head = Buffer.alloc(8);
    head.writeUInt32BE(body.length, 0);
    head.write(type, 4, "latin1");
    const crc = Buffer.alloc(4);
    crc.writeUInt32BE(zlib.crc32(Buffer.concat([head.subarray(4), body])) >>> 0, 0);
    return Buffer.concat([head, body, crc]);
  };
  const header = Buffer.alloc(13);
  header.writeUInt32BE(width, 0);
  header.writeUInt32BE(height, 4);
  header[8] = 8;
  header[9] = color;
  return Buffer.concat([
    Buffer.from([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a]),
    chunk("IHDR", header),
    chunk("IDAT", zlib.deflateSync(raw)),
    chunk("IEND", Buffer.alloc(0)),
  ]);
}

// ---- the PNG reader and the pixel rule ----------------------------------------------------------

await check("a picture written and read again is the same picture", () => {
  const picture = flat(7, 5, [10, 20, 30, 200]);
  picture.data[4] = 99;
  picture.data[100] = 7;
  const back = decodePng(encodePng(picture));
  assert.equal(back.width, 7);
  assert.equal(back.height, 5);
  assert.deepEqual([...back.data], [...picture.data]);
});

await check("the reader undoes each of the five row filters", () => {
  const width = 6;
  const height = 4;
  const plain = Buffer.alloc(width * height * 3);
  for (let i = 0; i < plain.length; i += 1) plain[i] = (i * 37 + (i >> 2) * 11) & 0xff;
  for (let filter = 0; filter <= 4; filter += 1) {
    const back = decodePng(pngWithFilter(width, height, 3, 2, filter, plain));
    for (let i = 0; i < width * height; i += 1) {
      assert.deepEqual([...back.data.subarray(i * 4, i * 4 + 4)], [plain[i * 3], plain[i * 3 + 1], plain[i * 3 + 2], 255], `filter ${filter}, pixel ${i}`);
    }
  }
});

await check("the reader takes grey pictures and grey pictures with alpha", () => {
  const grey = Buffer.from([0, 64, 128, 255]);
  const back = decodePng(pngWithFilter(2, 2, 1, 0, 1, grey));
  assert.deepEqual([...back.data.subarray(4, 8)], [64, 64, 64, 255]);
  const alpha = Buffer.from([10, 200, 20, 100]);
  const other = decodePng(pngWithFilter(2, 1, 2, 4, 0, alpha));
  assert.deepEqual([...other.data], [10, 10, 10, 200, 20, 20, 20, 100]);
});

await check("a file that is not a PNG, or is interlaced, is refused", () => {
  assert.throws(() => decodePng(Buffer.from("GIF89a....")), /not a PNG/);
  const picture = encodePng(flat(2, 2, [0, 0, 0]));
  picture[28] = 1; // the interlace byte of the header
  assert.throws(() => decodePng(picture), /unsupported PNG/);
});

await check("a pixel counts when a channel differs by more than 48, and not at 48", () => {
  const base = flat(10, 10, [100, 100, 100]);
  const at48 = flat(10, 10, [100, 100, 100]);
  at48.data[0] = 148;
  assert.equal(comparePixels(base, at48).over, 0);
  const at49 = flat(10, 10, [100, 100, 100]);
  at49.data[0] = 149;
  assert.equal(comparePixels(base, at49).over, 1);
  const inBlue = flat(10, 10, [100, 100, 100]);
  inBlue.data[6] = 40;
  assert.equal(comparePixels(base, inBlue).over, 1);
  assert.deepEqual(comparePixels(base, inBlue).box, [1, 0, 1, 0]);
});

await check("two sizes never compare as equal", () => {
  const answer = comparePixels(flat(4, 4, [0, 0, 0]), flat(4, 5, [0, 0, 0]));
  assert.equal(answer.sameSize, false);
  assert.equal(failsRule(answer), true);
});

await check("the rule lets one pixel in a thousand through and no more", () => {
  const base = flat(100, 100, [0, 0, 0]);
  const some = (count) => {
    const picture = flat(100, 100, [0, 0, 0]);
    for (let i = 0; i < count; i += 1) picture.data[i * 4] = 255;
    return picture;
  };
  assert.equal(failsRule(comparePixels(base, some(10))), false);
  assert.equal(failsRule(comparePixels(base, some(11))), true);
  assert.equal(failsRule(comparePixels(base, base)), false);
});

await check("the picture of a difference shows the pixels over the threshold in red", () => {
  const base = flat(4, 4, [255, 255, 255]);
  const other = flat(4, 4, [255, 255, 255]);
  other.data.set([0, 0, 0, 255], 5 * 4);
  const picture = decodePng(diffPicture(base, other));
  assert.deepEqual([...picture.data.subarray(5 * 4, 5 * 4 + 4)], [255, 0, 0, 255]);
  assert.deepEqual([...picture.data.subarray(0, 4)], [255, 255, 255, 255]);
});

// ---- the diff of two trees ----------------------------------------------------------------------

const node = (t, props = {}, k) => ({ t, ...props, ...(k ? { k } : {}) });

await check("one missing element is one difference and does not move the elements after it", () => {
  const left = node("div", { id: "root" }, [node("p", { c: ["a"], text: "one" }), node("p", { c: ["b"], text: "two" }), node("p", { c: ["c"], text: "three" })]);
  const right = node("div", { id: "root" }, [node("p", { c: ["a"], text: "one" }), node("p", { c: ["c"], text: "three" })]);
  const diffs = diffTrees(left, right);
  assert.equal(diffs.length, 1);
  assert.equal(diffs[0].field, "element");
  assert.match(diffs[0].path, /p\.b$/);
  assert.equal(diffs[0].new, "missing");
});

await check("a changed class, text, aria attribute or hidden flag is named", () => {
  const left = node("div", { id: "x", c: ["a"], text: "hello", aria: { "aria-label": "one" } });
  const right = node("div", { id: "x", c: ["a", "b"], text: "hallo", aria: { "aria-label": "two" }, hidden: true });
  const fields = diffTrees(left, right).map((diff) => diff.field).sort();
  assert.deepEqual(fields, ["aria", "c", "hidden", "text"]);
});

await check("what only a person meets (title, value) is an extra difference", () => {
  const left = node("input", { id: "i", x: { value: "a", title: "t" } });
  const right = node("input", { id: "i", x: { value: "b", title: "t" } });
  const diffs = diffTrees(left, right);
  assert.deepEqual(diffs.map((diff) => [diff.part, diff.field]), [["extra", "value"]]);
});

await check("a snapshot diff names ids, the Tab order and the title", () => {
  const snap = (over = {}) => ({ title: "t", html: { lang: "en" }, body: { classes: [] }, ids: ["a", "b"], tabbables: ["button#a", "input#b"], tree: node("body"), ...over });
  assert.deepEqual(diffSnapshots(snap(), snap()), []);
  const ids = diffSnapshots(snap(), snap({ ids: ["a", "c"] }));
  assert.deepEqual(ids.map((diff) => [diff.old, diff.new]), [["b", "missing"], ["missing", "c"]]);
  const order = diffSnapshots(snap(), snap({ tabbables: ["input#b", "button#a"] }));
  assert.ok(order.some((diff) => diff.path === "tab order"));
  const title = diffSnapshots(snap(), snap({ title: "u" }));
  assert.equal(title[0].field, "title");
});

// ---- the lines of the log -----------------------------------------------------------------------

await check("the log keeps errors and warnings and leaves out what Playwright itself says", () => {
  const logs = {
    console: [
      { type: "log", text: "[aiia] started" },
      { type: "warning", text: "Service Worker registration blocked by Playwright" },
      { type: "warning", text: "Config load failed: x at http://127.0.0.1:5001/" },
      { type: "error", text: "Failed to load resource: net::ERR_CONNECTION_REFUSED" },
    ],
    errors: ["boom"],
    failed: ["GET /x net::ERR_FAILED", "GET /api/tasks cancelled", "GET /api/tasks net::ERR_ABORTED"],
    http: [],
  };
  const all = logLines(logs);
  assert.equal(all.length, 4, "a cancelled read is not a line");
  assert.ok(all.includes("console.warning: Config load failed: x at http://HOST/"));
  const quiet = logLines(logs, { network: false });
  assert.deepEqual(quiet, ["console.warning: Config load failed: x at http://HOST/", "pageerror: boom"]);
});

// ---- the DOM of a page, read in a browser -------------------------------------------------------

const DOCUMENT = `<!doctype html><html lang="en"><head><title>Doc</title></head><body class="b2 b1">
<div id="a" class="z y x" role="dialog" aria-label="Hello   world" data-k="v?v=12ab" hidden>text  one<span>two</span></div>
<button id="btn" class="go" data-aiia-submit-click-wired="1" data-rendered-content="x" aria-pressed="true" data-keep="1">Go</button>
<svg id="pic"><path d="M0 0"/><text>inner</text></svg>
<a id="lnk" href="/static/app.js?v=abc123" nonce="nonce-AbC_1">link</a>
<input id="field" type="text" value="typed" tabindex="3">
<div id="gone" style="display:none"><p id="deep">inside</p></div>
<script>window.x = 1;</script>
</body></html>`;

await check("the page reduces to tags, ids, sorted classes, roles, aria, data and text", async () => {
  const playwright = loadPlaywright();
  const browser = await playwright.chromium.launch();
  try {
    const page = await browser.newPage();
    await page.setContent(DOCUMENT);
    const snap = await page.evaluate(pageSnapshot);
    assert.equal(snap.title, "Doc");
    assert.deepEqual(snap.body.classes, ["b1", "b2"]);
    assert.deepEqual(snap.ids, ["a", "btn", "pic", "lnk", "field", "gone", "deep"]);
    const [box, button, picture, link, field, gone] = snap.tree.k;
    assert.deepEqual(box.c, ["x", "y", "z"]);
    assert.equal(box.role, "dialog");
    assert.deepEqual(box.aria, { "aria-label": "Hello world" });
    assert.deepEqual(box.data, { "data-k": "v?v=" });
    assert.equal(box.hidden, true);
    assert.equal(box.text, "text one");
    assert.equal(box.k[0].text, "two");
    // The wiring marks are counted and left out of the tree.
    assert.deepEqual(button.data, { "data-keep": "1" });
    assert.deepEqual(snap.marks.sort(), ["data-aiia-submit-click-wired", "data-rendered-content"]);
    assert.equal(picture.k, undefined);
    assert.equal(link.x.href, "/static/app.js?v=");
    assert.equal(field.x.value, "typed");
    assert.equal(gone.hiddenTop, true);
    assert.equal(gone.k[0].hiddenTop, undefined);
    // A positive tab index comes first, then the document order. The hidden box is not reachable.
    assert.deepEqual(snap.tabbables, ["input#field", "button#btn.go", "a#lnk"]);
  } finally {
    await browser.close();
  }
});

await check("the whole chain sees a class on body and a border that only one of two pages has", async () => {
  const playwright = loadPlaywright();
  const browser = await playwright.chromium.launch();
  try {
    const left = await browser.newPage({ viewport: { width: 400, height: 300 } });
    const right = await browser.newPage({ viewport: { width: 400, height: 300 } });
    await left.setContent(DOCUMENT);
    await right.setContent(DOCUMENT);
    assert.deepEqual(diffSnapshots(await left.evaluate(pageSnapshot), await right.evaluate(pageSnapshot)), []);
    assert.equal(failsRule(comparePixels(decodePng(await left.screenshot()), decodePng(await right.screenshot()))), false);
    await right.addStyleTag({ content: "body { border-top: 8px solid #c0392b !important; }" });
    await right.evaluate(() => document.body.classList.add("k-control"));
    const diffs = diffSnapshots(await left.evaluate(pageSnapshot), await right.evaluate(pageSnapshot));
    assert.ok(diffs.some((diff) => diff.field === "c"), "the class is seen");
    assert.equal(failsRule(comparePixels(decodePng(await left.screenshot()), decodePng(await right.screenshot()))), true, "the border is seen");
  } finally {
    await browser.close();
  }
});

const failed = results.filter((result) => !result.pass);
console.log(`\n${results.length - failed.length} of ${results.length} checks pass.`);
process.exitCode = failed.length ? 1 : 0;
