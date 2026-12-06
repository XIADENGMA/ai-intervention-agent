#!/usr/bin/env node
// Browser test of slice S6 (the pictures of the composer), in Chromium and WebKit.
//
// What it does:
//   1. Starts the Python oracle and a proxy in front of it (`tools/ui-dev/lib.mjs`). The proxy
//      serves the Rust page at `site.base`. The oracle serves the old page at `oracle.base`.
//      The oracle gets one task, so that the old page shows its composer and submits to
//      `/api/tasks/<id>/submit`.
//   2. Makes the pictures it needs (JPEG, PNG with and without alpha, WebP, GIF, BMP, a huge noise
//      JPEG, a tiny PNG, a JPEG with an EXIF rotation, files that must be refused) once, in
//      Chromium, and keeps them in `$WORK/fixtures`.
//   3. Runs the same steps on both pages and compares what the rows of `parity-checklist.md` name:
//      D-09 to D-15, and the object URLs of F-019. The old page is the oracle.
//   4. Writes every check to a report, with the engine, the row and the difference for a failure.
//
// What goes up. The old page is made to submit, and the route handler keeps the body of the
// request to `/api/tasks/<id>/submit` and answers 500, so the picture list stays. The Rust page has
// no submit yet (slice S4), so the test reads the files that the composer would send through the
// export `image_answer_files`. Both give a name, a type, a size, the pixels and a SHA-256.
//
// Prerequisites:
//   - `cargo xtask build-ui` has written `crates/ai-intervention-agent/assets/wasm/`.
//   - `npm i playwright@1.64.0` in `PLAYWRIGHT_DIR` (default `/private/tmp/aiia-pw`).
//   - `AIIA_ORACLE_ROOT` names a worktree of the tag `python-oracle-final`, and
//     `AIIA_ORACLE_PYTHON` names the Python that can import the baseline. Without the
//     worktree the script prints `skipped` and exits with status 0.
//
// Usage:
//   node tools/browser/s6_images.mjs [--engine chromium|webkit] [--only NAME] [--out FILE]
// Sections: wiring, intake, limits, paste, drop, modal, strip, urls, park, teardown.

import crypto from "node:crypto";
import fs from "node:fs";
import path from "node:path";

import { allowNoise, captureConsole, loadPlaywright, openPage, skipWithoutOracle, sleep, startSite, wasmManifest } from "../ui-dev/lib.mjs";

// The Python oracle is the backend of this script or its reference. Without it the script says so
// and exits with status 0.
skipWithoutOracle();

// K-02: the console lines that this script provokes on purpose. Each pattern names a failure that
// a section injects. A line that no pattern names is listed at the end and counts as a finding.
allowNoise(/^Failed to load resource: (?:net::ERR_FILE_NOT_FOUND|The operation couldn.t be completed\. \(WebKitBlobResource error \d+\.\)) @ blob:$/, "a section revokes object addresses, and the page that loads one afterwards fails");

const WORK = process.env.AIIA_BROWSER_WORK || "/private/tmp/aiia-ui-s6-browser";

const args = process.argv.slice(2);
const option = (name, fallback) => {
  const at = args.indexOf(`--${name}`);
  return at >= 0 ? args[at + 1] : fallback;
};
const ENGINES = option("engine", "chromium,webkit").split(",");
const ONLY = option("only", "");
const OUT = option("out", path.join(WORK, "report.json"));
const CASES = option("cases", "");
const REPEAT = Number(option("repeat", "1"));

const playwright = loadPlaywright();
const VERSION = wasmManifest().version;
const APP_URL = `/static/js/wasm/app.js?v=${VERSION}`;
const FIXTURES = path.join(WORK, "fixtures");
const TASK_ID = "s6-task";

const results = [];
function check(engine, row, name, pass, detail = "") {
  results.push({ engine, row, name, pass: Boolean(pass), detail });
  console.log(`[${engine}] ${row} ${pass ? "pass" : "FAIL"}  ${name}${detail ? `  (${detail})` : ""}`);
}
// Two answers are the same when every text is the same. The lookup of the Rust page fills
// `{{name}}` and renders the ICU blocks, so a text of the Rust page that still holds one is a
// failure. `templated` counts them, and the last row of the run says it must be zero.
let templated = 0;
const FILLER = /\{\{\w+\}\}|\{\w+,\s*(?:plural|selectordinal|select),/;
function fits(old, fresh) {
  if (typeof old === "string" && typeof fresh === "string") {
    if (old !== fresh && FILLER.test(fresh) && !FILLER.test(old)) templated += 1;
    return old === fresh;
  }
  if (Array.isArray(old) && Array.isArray(fresh)) return old.length === fresh.length && old.every((item, index) => fits(item, fresh[index]));
  if (old && fresh && typeof old === "object" && typeof fresh === "object") {
    return [...new Set([...Object.keys(old), ...Object.keys(fresh)])].every((key) => fits(old[key], fresh[key]));
  }
  return old === fresh;
}
const same = (a, b) => fits(a, b);
const show = (value) => JSON.stringify(value).slice(0, 400);
// The keys in which two answers differ, with both values.
const diffs = (a, b) => {
  const out = Object.keys({ ...a, ...b }).filter((key) => !same(a[key], b[key])).map((key) => `${key}: old ${show(a[key])} new ${show(b[key])}`);
  return out.length ? out.join(" | ") : "";
};

// Runs before every script of every page of a context.
function installHelpers() {
  // The lines of the status bar, in order: every text that is written into the inline line or
  // the toast. A write is caught in the setter, because two lines written in one task would
  // reach an observer as the last one only.
  window.__status = [];
  const original = Object.getOwnPropertyDescriptor(Node.prototype, "textContent");
  Object.defineProperty(Node.prototype, "textContent", {
    configurable: true,
    enumerable: original.enumerable,
    get: original.get,
    set(value) {
      if (this.id === "status-message" || this.id === "no-content-status-message" || this.id === "_aiia-toast") {
        const text = String(value);
        if (text) window.__status.push({ id: this.id, text });
      }
      original.set.call(this, value);
    },
  });

  // A name, a type, a size, the pixels and the SHA-256 of each file.
  window.__describe = async (files) => {
    const hex = (buffer) => [...new Uint8Array(buffer)].map((byte) => byte.toString(16).padStart(2, "0")).join("");
    const out = [];
    for (const file of files) {
      if (!file) {
        out.push(null);
        continue;
      }
      const buffer = await file.arrayBuffer();
      const digest = await crypto.subtle.digest("SHA-256", buffer);
      let dims = null;
      try {
        const bitmap = await createImageBitmap(file);
        dims = [bitmap.width, bitmap.height];
        bitmap.close();
      } catch (_error) {
        dims = null;
      }
      out.push({ name: file.name, type: file.type, size: file.size, hash: hex(digest), dims });
    }
    return out;
  };

  window.__bytes = (list) => Uint8Array.from(list);

  // A paste event on the element that has the focus. Gives whether the page cancelled it.
  window.__paste = (spec) => {
    const transfer = new DataTransfer();
    for (const file of spec.files || []) {
      transfer.items.add(new File([Uint8Array.from(file.bytes)], file.name, { type: file.type, lastModified: file.lastModified || 1700000000000 }));
    }
    if (spec.text !== undefined) transfer.setData("text/plain", spec.text);
    if (spec.html !== undefined) transfer.setData("text/html", spec.html);
    const event = new ClipboardEvent("paste", { clipboardData: transfer, bubbles: true, cancelable: true });
    // Firefox ignores `clipboardData` in the constructor and gives the event an empty DataTransfer,
    // so the data would never reach the page. The property of the instance shadows the empty one.
    if (event.clipboardData !== transfer) Object.defineProperty(event, "clipboardData", { value: transfer });
    (document.activeElement || document.body).dispatchEvent(event);
    return event.defaultPrevented;
  };

  // A drag event on `#feedback-text`. Gives whether the page cancelled it.
  window.__drag = (type, spec) => {
    const transfer = new DataTransfer();
    for (const file of spec.files || []) {
      transfer.items.add(new File([Uint8Array.from(file.bytes)], file.name, { type: file.type, lastModified: file.lastModified || 1700000000000 }));
    }
    if (spec.text !== undefined) transfer.setData("text/plain", spec.text);
    const event = new DragEvent(type, { dataTransfer: transfer, bubbles: true, cancelable: true });
    document.getElementById("feedback-text").dispatchEvent(event);
    return { prevented: event.defaultPrevented, effect: transfer.dropEffect };
  };

  window.__frames = (count) =>
    new Promise((resolve) => {
      const tick = (left) => (left <= 0 ? resolve() : requestAnimationFrame(() => tick(left - 1)));
      tick(count);
    });

  window.__element = (node) => {
    if (!node) return null;
    return `${node.tagName.toLowerCase()}${node.id ? `#${node.id}` : ""}${node.className && typeof node.className === "string" ? `.${node.className.split(/\s+/).join(".")}` : ""}`;
  };
}

// ---- the pictures --------------------------------------------------------------------------

// What the browser does not make itself: a GIF, a BMP, a JPEG with an EXIF rotation, text.
function gifBytes() {
  const head = Buffer.from("47494638396101000100800000ffffff00000021f90401000000002c00000000010001000002024401003b", "hex");
  const comment = Buffer.concat([Buffer.from([0x21, 0xfe, 120]), Buffer.alloc(120, 0x61), Buffer.from([0x00])]);
  // The comment goes after the logical screen and the colour table, before the picture.
  const start = 13 + 6;
  return Buffer.concat([head.subarray(0, start), comment, head.subarray(start)]);
}

function bmpBytes(side = 30) {
  const row = Math.ceil((side * 3) / 4) * 4;
  const out = Buffer.alloc(54 + row * side);
  out.write("BM", 0, "latin1");
  out.writeUInt32LE(out.length, 2);
  out.writeUInt32LE(54, 10);
  out.writeUInt32LE(40, 14);
  out.writeInt32LE(side, 18);
  out.writeInt32LE(side, 22);
  out.writeUInt16LE(1, 26);
  out.writeUInt16LE(24, 28);
  out.writeUInt32LE(row * side, 34);
  for (let y = 0; y < side; y += 1) {
    for (let x = 0; x < side; x += 1) {
      const at = 54 + y * row + x * 3;
      out[at] = (x * 255) / side;
      out[at + 1] = (y * 255) / side;
      out[at + 2] = 128;
    }
  }
  return out;
}

// An APP1 segment with the Exif orientation 6 (rotate 90 degrees clockwise) after the SOI marker.
function withOrientation(jpeg) {
  const tiff = Buffer.concat([
    Buffer.from("4d4d002a00000008", "hex"), // byte order, magic number, offset of the first directory
    Buffer.from("0001", "hex"), // one entry
    Buffer.from("011200030000000100060000", "hex"), // Orientation, SHORT, one value, 6
    Buffer.from("00000000", "hex"), // no next directory
  ]);
  const exif = Buffer.concat([Buffer.from("Exif\0\0", "latin1"), tiff]);
  const segment = Buffer.alloc(4);
  segment.writeUInt16BE(0xffe1, 0);
  segment.writeUInt16BE(exif.length + 2, 2);
  return Buffer.concat([jpeg.subarray(0, 2), segment, exif, jpeg.subarray(2)]);
}

async function makeFixtures() {
  const marker = path.join(FIXTURES, "made.json");
  if (fs.existsSync(marker)) return;
  fs.mkdirSync(FIXTURES, { recursive: true });
  const browser = await playwright.chromium.launch();
  try {
    const page = await (await browser.newContext()).newPage();
    await page.goto("about:blank");
    const made = await page.evaluate(async () => {
      const canvasOf = (width, height, paint) => {
        const canvas = document.createElement("canvas");
        canvas.width = width;
        canvas.height = height;
        paint(canvas.getContext("2d"), width, height);
        return canvas;
      };
      const blobOf = (canvas, type, quality) => new Promise((resolve) => canvas.toBlob(resolve, type, quality));
      const base64 = async (blob) => {
        const bytes = new Uint8Array(await blob.arrayBuffer());
        let text = "";
        for (let at = 0; at < bytes.length; at += 32768) text += String.fromCharCode(...bytes.subarray(at, at + 32768));
        return btoa(text);
      };
      const gradient = (g, w, h) => {
        const fill = g.createLinearGradient(0, 0, w, h);
        fill.addColorStop(0, "#d33");
        fill.addColorStop(0.5, "#3a3");
        fill.addColorStop(1, "#33d");
        g.fillStyle = fill;
        g.fillRect(0, 0, w, h);
        g.fillStyle = "rgba(255,255,255,0.8)";
        g.font = `${Math.floor(h / 8)}px sans-serif`;
        g.fillText("AIIA", w / 10, h / 2);
      };
      const noise = (g, w, h) => {
        const data = g.createImageData(w, h);
        for (let at = 0; at < data.data.length; at += 65536) crypto.getRandomValues(data.data.subarray(at, Math.min(at + 65536, data.data.length)));
        for (let at = 3; at < data.data.length; at += 4) data.data[at] = 255;
        g.putImageData(data, 0, 0);
      };
      const out = {};
      out["small.jpg"] = await base64(await blobOf(canvasOf(640, 480, gradient), "image/jpeg", 0.9));
      out["wide.jpg"] = await base64(await blobOf(canvasOf(3000, 2000, gradient), "image/jpeg", 0.92));
      out["rotated-base.jpg"] = await base64(await blobOf(canvasOf(3000, 2000, gradient), "image/jpeg", 0.92));
      // A noise picture of a size that the runner wants: over `min` and under `max` bytes.
      const noisy = async (width, height, min, max) => {
        const canvas = canvasOf(width, height, noise);
        for (const quality of [0.6, 0.7, 0.8, 0.9, 0.95]) {
          const blob = await blobOf(canvas, "image/jpeg", quality);
          if (blob.size > min && blob.size < max) return base64(blob);
        }
        return base64(await blobOf(canvas, "image/jpeg", 0.8));
      };
      out["noise-3mb.jpg"] = await noisy(1400, 1000, 2.4 * 1048576, 4.5 * 1048576);
      out["noise-6mb.jpg"] = await noisy(2400, 1800, 6 * 1048576, 9.5 * 1048576);
      out["alpha.png"] = await base64(
        await blobOf(
          canvasOf(1200, 800, (g, w, h) => {
            const fill = g.createRadialGradient(w / 2, h / 2, 10, w / 2, h / 2, w / 2);
            fill.addColorStop(0, "rgba(255,0,0,1)");
            fill.addColorStop(1, "rgba(0,0,255,0)");
            g.fillStyle = fill;
            g.fillRect(0, 0, w, h);
          }),
          "image/png",
        ),
      );
      out["opaque.png"] = await base64(await blobOf(canvasOf(2400, 1600, gradient), "image/png"));
      out["photo.webp"] = await base64(await blobOf(canvasOf(2000, 1500, gradient), "image/webp", 0.9));
      out["tiny.png"] = await base64(await blobOf(canvasOf(12, 12, noise), "image/png"));
      return out;
    });
    for (const [name, data] of Object.entries(made)) fs.writeFileSync(path.join(FIXTURES, name), Buffer.from(data, "base64"));
  } finally {
    await browser.close();
  }
  const put = (name, bytes) => fs.writeFileSync(path.join(FIXTURES, name), bytes);
  put("rotated.jpg", withOrientation(fs.readFileSync(path.join(FIXTURES, "rotated-base.jpg"))));
  put("anim.gif", gifBytes());
  put("tiny.bmp", bmpBytes());
  put("broken.jpg", crypto.randomBytes(4096));
  put("notes.txt", "These are notes, not a picture.\n".repeat(20));
  put("icon.svg", '<svg xmlns="http://www.w3.org/2000/svg" width="64" height="64"><rect width="64" height="64" fill="#36c"/></svg>'.repeat(2));
  put("huge-12mb.png", crypto.randomBytes(12 * 1048576));
  for (let index = 0; index <= 10; index += 1) {
    fs.copyFileSync(path.join(FIXTURES, "tiny.png"), path.join(FIXTURES, `many-${String(index).padStart(2, "0")}.png`));
  }
  fs.writeFileSync(marker, JSON.stringify({ made: new Date().toISOString() }));
}

const fixture = (name) => path.join(FIXTURES, name);
const bytesOf = (name) => [...fs.readFileSync(fixture(name))];

// ---- the pages -----------------------------------------------------------------------------

// WebKit prints one error when a click that the test sends reaches the permission request that a
// page makes on its first interaction (`autoRequestPermission`). The old page makes the same
// request and WebKit prints the same line for it (seen in the modal, strip and urls sections), so
// the Rust page may print it when the old page printed it too. A session without an old page
// allows nothing.
const SAME_IN_BOTH = [/^Notification prompting can only be done from a user gesture\.$/];
for (const pattern of SAME_IN_BOTH) allowNoise(pattern, "the old page prints the same line; each section compares the two pages");
const noise = (logs, reference = null) =>
  logs.console.filter(
    (entry) =>
      ["error", "warning"].includes(entry.type) &&
      !(reference && SAME_IN_BOTH.some((pattern) => pattern.test(entry.text)) && reference.console.some((other) => other.text === entry.text)),
  );

const call = (page, name, ...rest) =>
  page.evaluate(
    async ({ appUrl, name, rest }) => {
      const glue = await import(appUrl);
      return glue[name](...rest);
    },
    { appUrl: APP_URL, name, rest },
  );

async function openOld(context, url) {
  const page = await context.newPage();
  const logs = { console: [], errors: [] };
  captureConsole(page, logs);
  page.on("pageerror", (error) => logs.errors.push(String(error)));
  // The oracle limits the requests of a page, and a busy minute can leave the old page without its
  // task. A page that did not come up is loaded again after a pause.
  for (let attempt = 0; ; attempt += 1) {
    for (let tries = 0; tries < 6; tries += 1) {
      const response = await page.goto(url, { waitUntil: "load" });
      if (response && response.status() !== 429) break;
      await sleep(4000);
    }
    try {
      await page.waitForFunction(
        (taskId) => typeof selectedImages !== "undefined" && window.activeTaskId === taskId && getComputedStyle(document.getElementById("content-container")).display !== "none",
        TASK_ID,
        { timeout: 15000 },
      );
      break;
    } catch (error) {
      if (attempt >= 3) throw error;
      await sleep(6000);
    }
  }
  await sleep(300);
  return { page, logs };
}

// One page of one kind, with the same few calls whichever kind it is.
async function session(kind, context, running) {
  const opened = kind === "new" ? await openPage(context, `${running.site.base}/`) : await openOld(context, `${running.oracle.base}/`);
  await sleep(500);
  const { page, logs } = opened;
  const d = {
    kind,
    page,
    logs,
    async list() {
      if (kind === "new") return JSON.parse(await call(page, "image_list"));
      return page.evaluate(() =>
        selectedImages.map((item) => ({
          id: item.id,
          name: item.name,
          size: item.size,
          originalSize: item.originalSize,
          lastModified: item.lastModified,
          previewUrl: item.previewUrl || null,
          processing: Boolean(item.processing),
          type: item.file ? item.file.type : null,
          fileSize: item.file ? item.file.size : null,
          fileName: item.file ? item.file.name : null,
        })),
      );
    },
    // Wait until no picture is being shrunk, then a little more for the summary lines.
    async idle(limitMs = 60000) {
      await sleep(250);
      const end = Date.now() + limitMs;
      while (Date.now() < end) {
        const list = await d.list();
        if (list.every((item) => !item.processing)) break;
        await sleep(100);
      }
      await sleep(400);
    },
    // Wait until no new status line has come for `quietMs`. A batch of many files goes in groups
    // of three with a pause between the groups. Between two groups no picture is being shrunk,
    // so `idle` can end inside the pause, and the summary line is written after it has read.
    // Both pages are read after the same quiet time.
    async quiet(quietMs = 1200, limitMs = 20000) {
      const end = Date.now() + limitMs;
      let last = JSON.stringify(await d.status());
      let since = Date.now();
      while (Date.now() < end && Date.now() - since < quietMs) {
        await sleep(100);
        const now = JSON.stringify(await d.status());
        if (now !== last) {
          last = now;
          since = Date.now();
        }
      }
    },
    async reset() {
      await page.evaluate(() => {
        window.__status.length = 0;
      });
    },
    async clear() {
      await page.evaluate(() => document.getElementById("clear-all-images-btn").click());
      await sleep(100);
    },
    async pick(names) {
      await page.setInputFiles("#file-upload-input", [].concat(names).map(fixture));
    },
    status: () => page.evaluate(() => window.__status.map((line) => line.text)),
    // The strip as text, with the ids and the object URLs made equal.
    async tiles() {
      const html = await page.evaluate(() => document.getElementById("image-previews").innerHTML);
      return stamp(html.replace(/blob:[^"'\s)]+/g, "blob:URL").replace(/preview-[0-9.]+/g, "preview-ID"));
    },
    // The counter, the container and the clear button.
    chrome: () =>
      page.evaluate(() => ({
        count: document.getElementById("image-count").textContent,
        container: document.getElementById("image-preview-container").className,
        containerShown: getComputedStyle(document.getElementById("image-preview-container")).display !== "none",
      })),
    // What would be sent: the files of the pictures, described.
    async files() {
      if (kind === "new") {
        return page.evaluate(
          async ({ appUrl }) => {
            const glue = await import(appUrl);
            return window.__describe(await glue.image_answer_files());
          },
          { appUrl: APP_URL },
        );
      }
      return page.evaluate(() => window.__describe(selectedImages.map((item) => item.file)));
    },
    // The old page really submits, and the body is kept. The Rust page has no submit.
    // Whether the route of this engine stops a request with a file in its body. When it does not
    // (WebKit), the request would reach the oracle and take the task away, so the page must not submit.
    async capturable() {
      if (d.canCapture !== undefined) return d.canCapture;
      let seen = false;
      const probe = "**/api/tasks/s6-probe/submit";
      const handler = async (route) => {
        seen = true;
        await route.fulfill({ status: 500, contentType: "application/json", body: "{}" });
      };
      await page.route(probe, handler);
      await page.evaluate(() => {
        const form = new FormData();
        form.append("image_0", new File([new Uint8Array([1, 2, 3])], "probe.png", { type: "image/png" }));
        return fetch("/api/tasks/s6-probe/submit", { method: "POST", body: form }).then(() => null, () => null);
      });
      await page.unroute(probe, handler);
      d.canCapture = seen;
      return seen;
    },
    async uploaded() {
      if (kind === "new" || !(await d.capturable())) return null;
      let captured = null;
      const handler = async (route) => {
        const request = route.request();
        captured = { body: await request.postDataBuffer(), type: request.headers()["content-type"] || "" };
        await route.fulfill({ status: 500, contentType: "application/json", body: JSON.stringify({ success: false, error: "s6 test" }) });
      };
      await page.route(`**/api/tasks/${TASK_ID}/submit`, handler);
      await page.evaluate(() => submitFeedback()).catch(() => {});
      await page.unroute(`**/api/tasks/${TASK_ID}/submit`, handler);
      if (process.env.AIIA_S6_DEBUG) {
        const view = await page.evaluate(() => ({ content: getComputedStyle(document.getElementById("content-container")).display, empty: getComputedStyle(document.getElementById("no-content-container")).display, active: window.activeTaskId }));
        console.log("DEBUG after submit", JSON.stringify(view), JSON.stringify(logs.console.slice(-12)));
      }
      if (process.env.AIIA_S6_DEBUG) {
        const view = await page.evaluate(() => ({ content: getComputedStyle(document.getElementById("content-container")).display, empty: getComputedStyle(document.getElementById("no-content-container")).display, active: window.activeTaskId }));
        console.log("DEBUG after submit", JSON.stringify(view), JSON.stringify(logs.console.slice(-12)));
      }
      if (!captured || !captured.body) return null;
      return parseMultipart(captured.body, captured.type)
        .filter((part) => part.filename !== undefined)
        .map((part) => ({ field: part.name, name: part.filename, type: part.type, size: part.body.length, hash: crypto.createHash("sha256").update(part.body).digest("hex") }));
    },
    async focusBox() {
      await page.evaluate(() => document.getElementById("feedback-text").focus());
    },
    async blurBox() {
      await page.evaluate(() => document.activeElement && document.activeElement.blur());
    },
  };
  return d;
}

function parseMultipart(buffer, contentType) {
  const found = /boundary=(?:"([^"]+)"|([^;]+))/.exec(contentType);
  if (!found) return [];
  const marker = Buffer.from(`--${found[1] || found[2]}`);
  const parts = [];
  let at = buffer.indexOf(marker);
  while (at >= 0) {
    const next = buffer.indexOf(marker, at + marker.length);
    if (next < 0) break;
    const raw = buffer.subarray(at + marker.length + 2, next - 2);
    const split = raw.indexOf("\r\n\r\n");
    const head = raw.subarray(0, split).toString("utf8");
    const named = /name="([^"]*)"/.exec(head);
    const filed = /filename="([^"]*)"/.exec(head);
    const typed = /content-type:\s*([^\r\n]+)/i.exec(head);
    parts.push({ name: named && named[1], filename: filed ? filed[1] : undefined, type: typed && typed[1], body: raw.subarray(split + 4) });
    at = next;
  }
  return parts;
}

// Both pages of a context, ready.
async function pair(browser, running) {
  const context = await browser.newContext({ viewport: { width: 1280, height: 900 }, locale: "en-US" });
  await context.addInitScript(installHelpers);
  const old = await session("old", context, running);
  const fresh = await session("new", context, running);
  return { context, old, fresh, both: [old, fresh] };
}

// Run `step(d)` on the old page and then on the new one and give both answers.
async function onBoth(pages, step) {
  await pages.old.page.bringToFront();
  const old = await step(pages.old);
  await pages.fresh.page.bringToFront();
  const fresh = await step(pages.fresh);
  return { old, fresh };
}

// A picture that came from the clipboard is named after the time of the paste.
const stamp = (text) => (typeof text === "string" ? text.replace(/\d{10,}/g, "TIME") : text);
const trim = (list) => list.map((item) => ({ name: stamp(item.name), type: item.type, originalSize: item.originalSize, fileName: stamp(item.fileName) }));

// ---- the sections --------------------------------------------------------------------------

async function wiringSection(E, browser, running, getPair) {
  const pages = await getPair();
  const marks = await onBoth(pages, (d) =>
    d.page.evaluate(() =>
      ["upload-image-btn", "file-upload-input", "clear-all-images-btn", "image-modal"].map((id) => {
        const el = document.getElementById(id);
        return [id, el.getAttribute("data-aiia-image-upload-wired"), el.getAttribute("data-aiia-inited")];
      }),
    ),
  );
  check(E, "D-09", "the picker, the input, the clear button and the large view carry the same markers", same(marks.old, marks.fresh), show(marks));
  // The button opens the file chooser, and the files of the chooser reach the list.
  const chosen = await onBoth(pages, async (d) => {
    await d.clear();
    await d.reset();
    const [chooser] = await Promise.all([d.page.waitForEvent("filechooser", { timeout: 5000 }), d.page.click("#upload-image-btn")]);
    await chooser.setFiles([fixture("small.jpg")]);
    await d.idle();
    return { list: trim(await d.list()), tiles: await d.tiles(), chrome: await d.chrome() };
  });
  check(E, "D-09", "the upload button opens the chooser and the chosen file becomes a tile", same(chosen.old, chosen.fresh) && chosen.fresh.list.length === 1, diffs(chosen.old, chosen.fresh) || show(chosen.fresh.list));
  // The input is emptied so that the same file can be chosen again.
  const emptied = await onBoth(pages, (d) => d.page.evaluate(() => document.getElementById("file-upload-input").value));
  check(E, "D-09", "the input is empty after a choice", emptied.old === "" && emptied.fresh === "", show(emptied));
  const noisy = noise(pages.fresh.logs, pages.old.logs);
  check(E, "D-09", "the Rust page logs no error or warning", noisy.length === 0 && pages.fresh.logs.errors.length === 0, show(noisy));
}

const INTAKE = [
  ["photo-small", "small.jpg", "D-09"],
  ["photo-wide", "wide.jpg", "D-12"],
  ["noise-3mb", "noise-3mb.jpg", "D-12"],
  ["noise-6mb", "noise-6mb.jpg", "D-12"],
  ["alpha-png", "alpha.png", "D-12"],
  ["opaque-png", "opaque.png", "D-12"],
  ["webp", "photo.webp", "D-12"],
  ["gif", "anim.gif", "D-11"],
  ["tiny-png", "tiny.png", "D-12"],
  ["bmp", "tiny.bmp", "D-12"],
  ["rotated-jpeg", "rotated.jpg", "D-12"],
  ["undecodable", "broken.jpg", "D-11"],
  ["text-file", "notes.txt", "D-11"],
  ["svg", "icon.svg", "D-11"],
  ["12mb-png", "huge-12mb.png", "D-11"],
];

async function intakeSection(E, browser, running, getPair) {
  const pages = await getPair();
  const sizes = [];
  const cases = INTAKE.filter(([id]) => !CASES || CASES.split(",").includes(id));
  const repeated = Array.from({ length: REPEAT }, (_, round) => cases.map(([id, file, row]) => [REPEAT > 1 ? `${id}#${round + 1}` : id, file, row])).flat();
  for (const [id, file, row] of repeated) {
    const seen = await onBoth(pages, async (d) => {
      await d.clear();
      await d.reset();
      await d.pick(file);
      await d.idle();
      const out = { status: await d.status(), list: await d.list(), tiles: await d.tiles(), chrome: await d.chrome() };
      out.files = out.list.length ? await d.files() : [];
      out.uploaded = out.list.length ? await d.uploaded() : null;
      return out;
    });
    const a = seen.old;
    const b = seen.fresh;
    check(E, row, `${id}: same status lines`, same(a.status, b.status), show({ old: a.status, new: b.status }));
    check(E, row, `${id}: same list (name, type, original size)`, same(trim(a.list), trim(b.list)), show({ old: trim(a.list), new: trim(b.list) }));
    const fa = a.files[0];
    const fb = b.files[0];
    const identical = Boolean(fa && fb && fa.hash === fb.hash);
    const ratio = fa && fb ? Math.abs(fa.size - fb.size) / Math.max(fa.size, fb.size) : 1;
    // The tile of a shrunk picture says the size of its new file. Both pages make the same calls on
    // the canvas, but the JPEG encoder of WebKit gives a few bytes more to the page that encodes
    // first after an earlier encode, whichever page that is: with the Rust page first, the two
    // sizes swap (45730 and 45720 bytes for wide.jpg, probed with the order of the pages reversed).
    // So two good shrinks can differ in the last digit of the tile. Then the strips are compared
    // with that size masked, and each tile must say the size of its own file. Files with identical
    // bytes keep the strict comparison.
    const reencoded = Boolean(fa && fb && !identical && fa.name === fb.name && fa.type === fb.type && same(fa.dims, fb.dims) && ratio <= 0.05);
    if (reencoded) {
      const masked = (html) => html.replace(/\([\d.,]+ KB\)/g, "(SIZE)");
      const shown = (html) => (/\(([\d.,]+) KB\)/.exec(html) || [])[1];
      const written = (size) => new Intl.NumberFormat("en-US", { maximumFractionDigits: 1 }).format(size / 1024);
      check(E, "D-09", `${id}: same strip, counter and container (the size of a re-encoded file aside)`, same(masked(a.tiles), masked(b.tiles)) && same(a.chrome, b.chrome), same(masked(a.tiles), masked(b.tiles)) ? show({ old: a.chrome, new: b.chrome }) : `old ${a.tiles.slice(0, 200)} new ${b.tiles.slice(0, 200)}`);
      check(E, "D-09", `${id}: each tile says the size of the file that goes up`, shown(a.tiles) === written(fa.size) && shown(b.tiles) === written(fb.size), show({ old: [shown(a.tiles), written(fa.size)], new: [shown(b.tiles), written(fb.size)] }));
    } else {
      check(E, "D-09", `${id}: same strip, counter and container`, same(a.tiles, b.tiles) && same(a.chrome, b.chrome), same(a.tiles, b.tiles) ? show({ old: a.chrome, new: b.chrome }) : `old ${a.tiles.slice(0, 160)} new ${b.tiles.slice(0, 160)}`);
    }
    if (a.files.length === 0 && b.files.length === 0) continue;
    sizes.push({ engine: E, id, old: fa && fa.size, new: fb && fb.size, type: fa && fa.type, identical });
    check(E, row, `${id}: the file that goes up has the same name, type and pixels`, fa && fb && fa.name === fb.name && fa.type === fb.type && same(fa.dims, fb.dims), show({ old: fa, new: fb }));
    check(E, row, `${id}: the size is in the same class (${fa && fa.size} against ${fb && fb.size} bytes)`, ratio <= 0.05, `${(ratio * 100).toFixed(2)}% apart${identical ? ", identical bytes" : ""}`);
    if (!a.uploaded && a.list.length) {
      results.push({ engine: E, row: "D-12", name: `${id}: the body of the upload could not be captured`, pass: true, detail: "SKIPPED: the engine gave no body for the route; the files held by the page were compared instead" });
      console.log(`[${E}] D-12 skip  ${id}: the body of the upload could not be captured`);
    }
    if (a.uploaded) {
      const held = a.files.map((f) => f && f.hash);
      const sent = a.uploaded.map((part) => part.hash);
      // A file that goes up as it was picked is backed by the disk. The route gets no bytes for it.
      const onDisk = a.uploaded.some((part, index) => part.size === 0 && a.files[index] && a.files[index].size > 0);
      if (onDisk) {
        results.push({ engine: E, row: "D-12", name: `${id}: the old page sends the bytes of the file it holds`, pass: true, detail: "SKIPPED: the body that the route sees has no bytes for a file that is backed by the disk" });
        console.log(`[${E}] D-12 skip  ${id}: the route sees no bytes for a file backed by the disk`);
      } else {
        check(E, "D-12", `${id}: the old page sends the bytes of the file it holds (the capture of the route)`, same(held, sent), show({ held: held.length, sent: sent.length }));
      }
    }
    const picked = crypto.createHash("sha256").update(fs.readFileSync(fixture(file))).digest("hex");
    check(E, "D-12", `${id}: both pages agree on whether the file went up as it was picked`, (fa.hash === picked) === (fb.hash === picked), `old ${fa.hash === picked}, new ${fb.hash === picked}`);
    if (id === "gif") {
      check(E, "D-11", "the GIF goes up as it was picked", fb.hash === crypto.createHash("sha256").update(fs.readFileSync(fixture(file))).digest("hex"), fb.hash);
    }
  }
  const noisy = noise(pages.fresh.logs, pages.old.logs);
  check(E, "D-09", "the Rust page logs no error or warning while it takes in pictures", noisy.length === 0 && pages.fresh.logs.errors.length === 0, show(noisy));
  console.log(`[${E}] sizes: ${JSON.stringify(sizes)}`);
  results.push({ engine: E, row: "sizes", name: "sizes of the files that go up", pass: true, detail: JSON.stringify(sizes) });
}

async function limitsSection(E, browser, running, getPair) {
  const pages = await getPair();
  const many = Array.from({ length: 11 }, (_, index) => `many-${String(index).padStart(2, "0")}.png`);
  const scenarios = [
    ["eleven pictures in one choice", "D-11", async (d) => d.pick(many)],
    ["a duplicate in a second choice", "D-11", async (d) => {
      await d.pick("tiny.png");
      await d.idle();
      await d.pick("tiny.png");
    }],
    ["the same file twice in one choice", "D-11", async (d) => d.pick(["tiny.png", "tiny.png"])],
    ["a JPEG, a text file and a 12 MiB file together", "D-11", async (d) => d.pick(["small.jpg", "notes.txt", "huge-12mb.png"])],
    ["a GIF and a PNG together", "D-11", async (d) => d.pick(["anim.gif", "tiny.png"])],
    ["four files in groups of three", "D-09", async (d) => d.pick(["small.jpg", "tiny.png", "alpha.png", "tiny.bmp"])],
  ];
  for (const [name, row, act] of scenarios) {
    const seen = await onBoth(pages, async (d) => {
      await d.clear();
      await d.reset();
      await act(d);
      await d.idle();
      await d.quiet();
      return { status: await d.status(), list: trim(await d.list()), tiles: await d.tiles(), chrome: await d.chrome() };
    });
    check(E, row, `${name}: same status lines`, same(seen.old.status, seen.fresh.status), show({ old: seen.old.status, new: seen.fresh.status }));
    check(E, row, `${name}: same list, strip and counter`, same(seen.old.list, seen.fresh.list) && same(seen.old.tiles, seen.fresh.tiles) && same(seen.old.chrome, seen.fresh.chrome), show({ old: seen.old.list.length, new: seen.fresh.list.length }));
    if (name.startsWith("eleven")) check(E, "D-11", "ten pictures are in the list and the eleventh was refused", seen.fresh.list.length === 10, String(seen.fresh.list.length));
  }
  const noisy = noise(pages.fresh.logs, pages.old.logs);
  check(E, "D-11", "the Rust page logs no error or warning at the limits", noisy.length === 0 && pages.fresh.logs.errors.length === 0, show(noisy));
}

const PNG_DATA_URI = () => `data:image/png;base64,${fs.readFileSync(fixture("tiny.png")).toString("base64")}`;

async function pasteSection(E, browser, running, getPair) {
  const pages = await getPair();
  const tinyPng = { name: "clip.png", type: "image/png", bytes: bytesOf("tiny.png") };
  const smallJpg = { name: "shot.jpg", type: "image/jpeg", bytes: bytesOf("small.jpg") };
  const scenarios = [
    ["D-10", "an image with the box not focused is ignored", false, { files: [tinyPng] }],
    ["D-09", "an image with the box focused is added and the paste is cancelled", true, { files: [tinyPng] }],
    ["D-09", "two images at once", true, { files: [tinyPng, smallJpg] }],
    ["D-09", "plain text is left to the browser", true, { text: "hello there" }],
    ["D-09", "an image and a text keep the text paste", true, { files: [tinyPng], text: "a caption" }],
    ["D-13", "text that is a PNG data URI becomes an image", true, { text: PNG_DATA_URI() }],
    ["D-13", "a data URI inside text/html becomes an image", true, { html: `<p><img src="${PNG_DATA_URI()}"></p>`, text: "" }],
    ["D-13", "a data URI of an unsupported type is plain text", true, { text: "data:image/svg+xml;base64,PHN2Zy8+" }],
    ["D-13", "a data URI of more than 15 MiB is skipped", true, { text: `data:image/png;base64,${"A".repeat(16 * 1048576)}` }],
    ["D-13", "a data URI that is not base64 is plain text", true, { text: "data:image/png;base64,@@@@" }],
  ];
  for (const [row, name, focused, spec] of scenarios) {
    const seen = await onBoth(pages, async (d) => {
      await d.clear();
      await d.reset();
      if (focused) await d.focusBox();
      else await d.blurBox();
      const prevented = await d.page.evaluate((spec) => window.__paste(spec), spec);
      await d.idle();
      return { prevented, status: await d.status(), list: trim(await d.list()), tiles: await d.tiles(), chrome: await d.chrome() };
    });
    check(E, row, `paste: ${name}`, same(seen.old, seen.fresh), show({ old: { p: seen.old.prevented, n: seen.old.list.length, s: seen.old.status }, new: { p: seen.fresh.prevented, n: seen.fresh.list.length, s: seen.fresh.status } }));
    if (name.startsWith("an image with the box not focused")) check(E, "D-10", "nothing is added when the box has no focus", seen.fresh.list.length === 0 && seen.fresh.prevented === false, show(seen.fresh));
    if (name.includes("becomes an image")) check(E, "D-13", `${name}: the Rust page holds one picture`, seen.fresh.list.length === 1 && seen.fresh.prevented === true, show(seen.fresh.list));
  }
  const noisy = noise(pages.fresh.logs, pages.old.logs);
  check(E, "D-13", "the Rust page logs no error or warning on paste", noisy.length === 0 && pages.fresh.logs.errors.length === 0, show(noisy));
}

async function dropSection(E, browser, running, getPair) {
  const pages = await getPair();
  const tinyPng = { name: "dropped.png", type: "image/png", bytes: bytesOf("tiny.png") };
  const sample = (d) =>
    d.page.evaluate(async () => {
      await window.__frames(3);
      return {
        overlay: document.getElementById("drag-overlay").className,
        box: document.getElementById("feedback-text").className,
      };
    });
  const seen = await onBoth(pages, async (d) => {
    await d.clear();
    await d.reset();
    const out = {};
    const drag = (type, spec) => d.page.evaluate(([type, spec]) => window.__drag(type, spec), [type, spec]);
    out.enterFiles = await drag("dragenter", { files: [tinyPng] });
    await sleep(200);
    out.afterEnter = await sample(d);
    out.over = await drag("dragover", { files: [tinyPng] });
    await sleep(120);
    out.afterOver = await sample(d);
    out.leave = await drag("dragleave", { files: [tinyPng] });
    await sleep(300);
    out.afterLeave = await sample(d);
    out.enterText = await drag("dragenter", { text: "words" });
    await sleep(200);
    out.afterText = await sample(d);
    out.leaveText = await drag("dragleave", { text: "words" });
    await sleep(300);
    out.enterAgain = await drag("dragenter", { files: [tinyPng] });
    await sleep(200);
    out.beforeDrop = await sample(d);
    out.drop = await drag("drop", { files: [tinyPng] });
    await d.idle();
    await sleep(300);
    out.afterDrop = await sample(d);
    out.status = await d.status();
    out.list = trim(await d.list());
    out.tiles = await d.tiles();
    return out;
  });
  for (const key of ["enterFiles", "afterEnter", "over", "afterOver", "leave", "afterLeave", "enterText", "afterText", "enterAgain", "beforeDrop", "drop", "afterDrop", "status", "list", "tiles"]) {
    check(E, "D-09", `drop: ${key} is the same`, same(seen.old[key], seen.fresh[key]), show({ old: seen.old[key], new: seen.fresh[key] }));
  }
  check(
    E,
    "D-09",
    "dragging files shows the overlay and the box class, a drop hides them and adds the picture",
    /\bhidden\b/.test(seen.fresh.afterLeave.overlay) === true &&
      !/\bhidden\b/.test(seen.fresh.afterEnter.overlay) &&
      /textarea-drag-over/.test(seen.fresh.afterEnter.box) &&
      /\bhidden\b/.test(seen.fresh.afterText.overlay) &&
      /\bhidden\b/.test(seen.fresh.afterDrop.overlay) &&
      seen.fresh.list.length === 1,
    show(seen.fresh),
  );
  // A full strip says so, and nothing is added.
  const full = await onBoth(pages, async (d) => {
    await d.clear();
    await d.reset();
    await d.pick(Array.from({ length: 10 }, (_, index) => `many-${String(index).padStart(2, "0")}.png`));
    await d.idle();
    await d.reset();
    const drop = await d.page.evaluate(([spec]) => window.__drag("drop", spec), [{ files: [tinyPng] }]);
    await d.idle();
    return { drop, status: await d.status(), count: (await d.list()).length };
  });
  check(E, "D-11", "a drop on a full strip is refused with the same words", same(full.old, full.fresh) && full.fresh.count === 10, show(full));
  const noisy = noise(pages.fresh.logs, pages.old.logs);
  check(E, "D-09", "the Rust page logs no error or warning on drag and drop", noisy.length === 0 && pages.fresh.logs.errors.length === 0, show(noisy));
}

async function modalSection(E, browser, running, getPair) {
  const pages = await getPair();
  // A tile is not a control, so the page body has the focus when a tile opens the view, and the close gives the focus
  // back to nothing. It stays on the hidden close button until the engine updates the rendering, which comes a few
  // ms after the close on a quiet machine and several hundred ms after it on a busy one
  // (`tools/browser/README.md`). A read first waits until the page has run its timers and has made two frames (it
  // gives up after 1.5 s for a page that makes no frames). It then waits again, 25 ms apart and for 3 s at most,
  // while the view is closed and holds the focus. A page that never moves the focus shows that state to the read.
  const afterFrames = (d) =>
    d.page.evaluate(
      () =>
        new Promise((resolve) => {
          const giveUp = setTimeout(resolve, 1500);
          setTimeout(() => {
            requestAnimationFrame(() =>
              requestAnimationFrame(() => {
                clearTimeout(giveUp);
                setTimeout(resolve, 0);
              }),
            );
          }, 0);
        }),
    );
  const closedViewHoldsFocus = (d) =>
    d.page.evaluate(() => {
      const modal = document.getElementById("image-modal");
      return (getComputedStyle(modal).display === "none" || modal.hidden) && modal.contains(document.activeElement);
    });
  const state = async (d) => {
    await afterFrames(d);
    for (let again = 0; again < 120 && (await closedViewHoldsFocus(d)); again += 1) await sleep(25);
    return d.page.evaluate(() => {
      const modal = document.getElementById("image-modal");
      const image = document.getElementById("modal-image");
      return {
        cls: modal.className,
        shown: getComputedStyle(modal).display !== "none",
        hidden: modal.hidden,
        imageIsBlob: (image.getAttribute("src") || "").startsWith("blob:"),
        alt: image.getAttribute("alt"),
        caption: document.getElementById("modal-info").textContent,
        focus: window.__element(document.activeElement),
      };
    });
  };
  const seen = await onBoth(pages, async (d) => {
    await d.clear();
    await d.reset();
    await d.pick(["small.jpg", "alpha.png"]);
    await d.idle();
    const out = {};
    out.closed = await state(d);
    await d.page.click("#image-previews .image-preview-item:first-child .image-preview-thumbnail");
    await sleep(400);
    out.opened = await state(d);
    out.tabs = [];
    for (const key of ["Tab", "Tab", "Shift+Tab", "Tab"]) {
      await d.page.keyboard.press(key);
      out.tabs.push((await state(d)).focus);
    }
    await d.page.keyboard.press("Escape");
    await sleep(300);
    out.afterEscape = await state(d);
    await d.page.click("#image-previews .image-preview-item:nth-child(2) .image-preview-thumbnail");
    await sleep(300);
    out.second = await state(d);
    await d.page.mouse.click(4, 4);
    await sleep(300);
    out.afterBackground = await state(d);
    await d.page.click("#image-previews .image-preview-item:first-child .image-preview-thumbnail");
    await sleep(300);
    await d.page.click("#image-modal .image-modal-close");
    await sleep(300);
    out.afterClose = await state(d);
    // The large view of a picture of the message of the agent.
    const src = (await d.list())[0].previewUrl;
    out.fromPrompt = await d.page.evaluate(
      async ({ appUrl, kind, src }) => {
        const glue = kind === "new" ? await import(appUrl) : null;
        const open = () => (kind === "new" ? glue.image_modal_open_from_prompt(src, "from the message") : openImageModal(src, "from the message", undefined, { source: "prompt" }));
        const close = () => (kind === "new" ? glue.image_modal_close_from_prompt() : closeImageModalFromPrompt());
        const modal = () => document.getElementById("image-modal");
        const frame = () => new Promise((resolve) => setTimeout(resolve, 300));
        const log = [];
        open();
        await frame();
        log.push({ cls: modal().className, caption: document.getElementById("modal-info").textContent, alt: document.getElementById("modal-image").getAttribute("alt") });
        close();
        await frame();
        log.push({ cls: modal().className });
        // A view that a tile opened is not closed by the message.
        document.querySelector("#image-previews .image-preview-thumbnail").click();
        await frame();
        close();
        await frame();
        log.push({ cls: modal().className });
        document.querySelector("#image-modal .image-modal-close").click();
        await frame();
        log.push({ cls: modal().className });
        return log;
      },
      { appUrl: APP_URL, kind: d.kind, src },
    );
    return out;
  });
  for (const key of ["closed", "opened", "tabs", "afterEscape", "second", "afterBackground", "afterClose", "fromPrompt"]) {
    check(E, "D-14", `modal: ${key} is the same`, same(seen.old[key], seen.fresh[key]), show({ old: seen.old[key], new: seen.fresh[key] }));
  }
  const o = seen.fresh.opened;
  check(E, "D-14", "a click on a thumbnail opens the view with a picture and a caption", o.shown && o.cls.includes("show") && o.imageIsBlob && o.caption.length > 0, show(o));
  check(E, "D-14", "Tab and Shift+Tab keep the focus in the view", seen.fresh.tabs.every((focus) => focus && focus.includes("image-modal-close")), show(seen.fresh.tabs));
  check(E, "D-14", "Escape closes the view, a background click and the close button too", !seen.fresh.afterEscape.shown && !seen.fresh.afterBackground.shown && !seen.fresh.afterClose.shown, show([seen.fresh.afterEscape.shown, seen.fresh.afterBackground.shown, seen.fresh.afterClose.shown]));
  const noisy = noise(pages.fresh.logs, pages.old.logs);
  check(E, "D-14", "the Rust page logs no error or warning in the large view", noisy.length === 0 && pages.fresh.logs.errors.length === 0, show(noisy));
}

async function stripSection(E, browser, running, getPair) {
  const pages = await getPair();
  const seen = await onBoth(pages, async (d) => {
    await d.clear();
    await d.reset();
    const out = {};
    // Both pages draw a tile on the next frame, so the frame rate of the engine says when the spinner is in the strip. Chromium
    // gave the Rust page its frame 21 to 134 ms after the choice and the old page its frame 1 to 2 ms after it, and a read at 120 ms
    // missed the spinner of the Rust page in one run of ten. A record of the nodes that were added keeps the spinner for a read that
    // comes at any time. The node itself is tested, not what is below it: the tile is added first and is filled when the frame comes.
    await d.page.evaluate(() => {
      const order = [];
      window.__tileOrder = order;
      new MutationObserver((records) => {
        for (const record of records) {
          for (const node of record.addedNodes) {
            if (node.nodeType !== 1) continue;
            const what = node.matches(".image-loading, .loading-spinner") ? "spinner" : node.matches(".image-preview-thumbnail") ? "thumbnail" : null;
            if (what && order[order.length - 1] !== what) order.push(what);
          }
        }
      }).observe(document.getElementById("image-previews"), { childList: true, subtree: true });
    });
    await d.pick(["noise-6mb.jpg"]);
    await sleep(120);
    out.spinnerChrome = await d.chrome();
    await d.idle();
    out.thumbnail = await d.tiles();
    out.order = await d.page.evaluate(() => window.__tileOrder.slice());
    await d.pick(["small.jpg", "alpha.png"]);
    await d.idle();
    out.three = { tiles: await d.tiles(), chrome: await d.chrome() };
    // The remove button of the middle tile.
    await d.page.evaluate(() => document.querySelectorAll("#image-previews .image-preview-remove")[1].click());
    await sleep(200);
    out.removed = { tiles: await d.tiles(), chrome: await d.chrome(), names: (await d.list()).map((item) => item.name) };
    await d.clear();
    out.cleared = { tiles: await d.tiles(), chrome: await d.chrome(), count: (await d.list()).length };
    return out;
  });
  for (const key of ["spinnerChrome", "thumbnail", "three", "removed", "cleared"]) {
    check(E, key === "removed" || key === "cleared" ? "D-15" : "D-09", `strip: ${key} is the same`, same(seen.old[key], seen.fresh[key]), show({ old: seen.old[key], new: seen.fresh[key] }));
  }
  check(
    E,
    "D-09",
    "while a big picture shrinks its tile shows the spinner, then the thumbnail",
    same(seen.old.order, seen.fresh.order) && seen.fresh.order.join() === "spinner,thumbnail" && seen.fresh.thumbnail.includes("image-preview-thumbnail"),
    show({ old: seen.old.order, new: seen.fresh.order }),
  );
  check(E, "D-15", "one tile is removed and then all are cleared", seen.fresh.removed.names.length === 2 && seen.fresh.cleared.count === 0 && seen.fresh.cleared.chrome.containerShown === false, show(seen.fresh.removed.names));
  const noisy = noise(pages.fresh.logs, pages.old.logs);
  check(E, "D-15", "the Rust page logs no error or warning on remove and clear", noisy.length === 0 && pages.fresh.logs.errors.length === 0, show(noisy));
}

async function urlsSection(E, browser, running, getPair) {
  const pages = await getPair();
  const tracked = (d) =>
    d.kind === "new"
      ? call(d.page, "image_urls").then((text) => JSON.parse(text))
      : d.page.evaluate(() => ({ tracked: [...objectURLs], interval: objectURLCleanupIntervalId !== null }));
  // The page may not fetch a blob (`connect-src 'self'`), but it may show one. Firefox answers a
  // revoked address from its image cache when the address is the one that it loaded, so each probe
  // adds a fragment of its own: the lookup of a blob ignores the fragment, the cache does not.
  const alive = (d, url) =>
    d.page.evaluate(
      (url) =>
        new Promise((resolve) => {
          const image = new Image();
          image.onload = () => resolve(true);
          image.onerror = () => resolve(false);
          image.src = `${url}#alive-${Math.random().toString(36).slice(2)}`;
        }),
      url,
    );
  const seen = await onBoth(pages, async (d) => {
    await d.clear();
    await d.reset();
    const out = {};
    await d.pick(["small.jpg", "alpha.png"]);
    await d.idle();
    const first = await tracked(d);
    out.afterAdd = { count: first.tracked.length, interval: first.interval };
    const list = await d.list();
    const urls = list.map((item) => item.previewUrl);
    out.liveBefore = await Promise.all(urls.map((url) => alive(d, url)));
    await d.page.evaluate(() => document.querySelectorAll("#image-previews .image-preview-remove")[0].click());
    await sleep(200);
    out.liveAfterRemove = [await alive(d, urls[0]), await alive(d, urls[1])];
    const afterRemove = await tracked(d);
    out.afterRemove = { count: afterRemove.tracked.length, interval: afterRemove.interval };
    // A page that goes into the back-forward cache keeps its pictures and stops the interval.
    await d.page.evaluate(() => window.dispatchEvent(new PageTransitionEvent("pagehide", { persisted: true })));
    await sleep(100);
    const persisted = await tracked(d);
    out.persisted = { count: persisted.tracked.length, interval: persisted.interval, pictures: (await d.list()).length };
    // A hidden page stops the interval and a shown page starts it again.
    await d.page.evaluate(() => {
      Object.defineProperty(document, "hidden", { configurable: true, get: () => false });
      document.dispatchEvent(new Event("visibilitychange"));
    });
    await sleep(100);
    const shown = await tracked(d);
    out.shown = { interval: shown.interval };
    await d.page.evaluate(() => {
      Object.defineProperty(document, "hidden", { configurable: true, get: () => true });
      document.dispatchEvent(new Event("visibilitychange"));
    });
    await sleep(100);
    out.hidden = { interval: (await tracked(d)).interval };
    await d.page.evaluate(() => {
      Object.defineProperty(document, "hidden", { configurable: true, get: () => false });
      document.dispatchEvent(new Event("visibilitychange"));
    });
    // A page that is gone lets go of every URL and empties the list.
    await d.page.evaluate(() => window.dispatchEvent(new PageTransitionEvent("pagehide", { persisted: false })));
    await sleep(200);
    const gone = await tracked(d);
    out.gone = { count: gone.tracked.length, interval: gone.interval, pictures: (await d.list()).length, remainingAlive: await alive(d, urls[1]) };
    return out;
  });
  for (const key of ["afterAdd", "liveBefore", "liveAfterRemove", "afterRemove", "persisted", "shown", "hidden", "gone"]) {
    check(E, "F-019", `object URLs: ${key} is the same`, same(seen.old[key], seen.fresh[key]), show({ old: seen.old[key], new: seen.fresh[key] }));
  }
  check(E, "F-019", "a removed picture's URL is revoked and the other one still loads", seen.fresh.liveBefore.every(Boolean) && seen.fresh.liveAfterRemove[0] === false && seen.fresh.liveAfterRemove[1] === true, show(seen.fresh.liveAfterRemove));
  check(E, "F-019", "a page that is gone has no URL, no interval and no picture", seen.fresh.gone.count === 0 && seen.fresh.gone.pictures === 0 && seen.fresh.gone.remainingAlive === false, show(seen.fresh.gone));
  // The probe above loads a URL that was revoked, and each engine logs that in its own words.
  const noisy = noise(pages.fresh.logs, pages.old.logs).filter((entry) => !/ERR_FILE_NOT_FOUND|WebKitBlobResource/.test(entry.text));
  check(E, "F-019", "the Rust page logs no error or warning around the URLs", noisy.length === 0 && pages.fresh.logs.errors.length === 0, show(noisy));
}

// The Rust page only: what a task switch does to the list. The switch belongs to slice S3, so the
// test calls the seams that it will call.
async function parkSection(E, browser, running) {
  const context = await browser.newContext({ viewport: { width: 1280, height: 900 }, locale: "en-US" });
  await context.addInitScript(installHelpers);
  try {
    const d = await session("new", context, running);
    const park = (name, ...rest) => call(d.page, name, ...rest);
    await d.pick(["small.jpg", "alpha.png"]);
    await d.idle();
    const before = await d.list();
    await park("image_set_active_task", "t1");
    await park("image_park", "t1");
    const emptied = { list: (await d.list()).length, tiles: await d.tiles(), parked: JSON.parse(await park("image_parked", "t1")) };
    check(E, "S6-park", "a parked list leaves the composer and the strip empty and the page state full", emptied.list === 0 && emptied.tiles === "" && emptied.parked.length === 2, show({ list: emptied.list, parked: emptied.parked.length }));
    await park("image_unpark", "t1");
    await d.idle();
    const back = await d.list();
    check(E, "S6-park", "the list that comes back shows the same pictures with tiles", back.length === 2 && same(back.map((item) => item.name), before.map((item) => item.name)) && (await d.tiles()).includes("image-preview-thumbnail"), show(back.map((item) => item.name)));
    // A picture that is still shrinking when the list is parked takes the shrunk file into the copy.
    await d.clear();
    await d.pick(["noise-6mb.jpg"]);
    await sleep(150);
    await park("image_park", "t2");
    const asParked = JSON.parse(await park("image_parked", "t2"));
    const sent = await d.page.evaluate(
      async ({ appUrl }) => {
        const glue = await import(appUrl);
        glue.image_set_active_task("t3");
        const files = await glue.image_task_files("t2");
        return [...files].map((file) => ({ name: file.name, type: file.type, size: file.size }));
      },
      { appUrl: APP_URL },
    );
    const original = fs.statSync(fixture("noise-6mb.jpg")).size;
    check(E, "S6-park", "an answer for the parked task waits for the shrink and sends the shrunk file", asParked.length === 1 && sent.length === 1 && sent[0].size < original, show({ asParked: asParked.map((item) => item.processing), sent, original }));
    // An answer that is asked for while the picture of the composer is still shrinking waits for the
    // shrink and sends the shrunk file (`waitForImageProcessing`, tests/test_answer_waits_for_image_compression_r947.py).
    // The call comes as soon as the picture is in the list, so that the shrink is still running.
    await d.clear();
    await d.pick(["noise-6mb.jpg"]);
    for (let tries = 0; tries < 200 && (await d.list()).length === 0; tries += 1) await sleep(5);
    const atOnce = await d.page.evaluate(
      async ({ appUrl }) => {
        const glue = await import(appUrl);
        const files = await glue.image_answer_files();
        return [...files].map((file) => (file ? { name: file.name, type: file.type, size: file.size } : null));
      },
      { appUrl: APP_URL },
    );
    check(E, "S6-park", "an answer asked for at once waits for the shrink and sends the shrunk file", atOnce.length === 1 && atOnce[0] !== null && atOnce[0].size < original, show(atOnce));
    const noisy = noise(d.logs);
    check(E, "S6-park", "the Rust page logs no error or warning on park and restore", noisy.length === 0 && d.logs.errors.length === 0, show(noisy));
  } finally {
    await context.close();
  }
}

async function teardownSection(E, browser, running) {
  const context = await browser.newContext({ viewport: { width: 1280, height: 900 }, locale: "en-US" });
  await context.addInitScript(installHelpers);
  try {
    const d = await session("new", context, running);
    await d.pick(["small.jpg"]);
    await d.idle();
    const outcome = await d.page.evaluate(
      async ({ appUrl }) => {
        const glue = await import(appUrl);
        glue.teardown();
        await new Promise((resolve) => setTimeout(resolve, 300));
        return { list: glue.image_list(), files: glue.image_files().length, modal: glue.image_modal_is_open(), park: glue.image_park("x"), urls: glue.image_urls() };
      },
      { appUrl: APP_URL },
    );
    check(E, "S6-teardown", "the exports refuse a page that is not running", outcome.list === "[]" && outcome.files === 0 && outcome.modal === false && outcome.park === false && outcome.urls === "null", show(outcome));
    // A choice and a paste after the teardown reach nothing.
    await d.page.setInputFiles("#file-upload-input", [fixture("tiny.png")]);
    await sleep(500);
    const pasted = await d.page.evaluate(() => {
      document.getElementById("feedback-text").focus();
      return window.__paste({ files: [{ name: "late.png", type: "image/png", bytes: [137, 80, 78, 71] }] });
    });
    await sleep(300);
    const tiles = await d.tiles();
    check(E, "S6-teardown", "after the teardown a choice and a paste add nothing and the paste is not cancelled", pasted === false && !tiles.includes("late.png"), show({ pasted, tiles: tiles.length }));
    check(E, "S6-teardown", "no console error", noise(d.logs).length === 0 && d.logs.errors.length === 0, show(noise(d.logs)));
  } finally {
    await context.close();
  }
  await lateShrinkCheck(E, browser, running);
}

// A shrink that is still running when the page is torn down ends after the context of the page is
// gone. It must end without a panic, and it must add nothing.
async function lateShrinkCheck(E, browser, running) {
  const context = await browser.newContext({ viewport: { width: 1280, height: 900 }, locale: "en-US" });
  await context.addInitScript(installHelpers);
  try {
    const d = await session("new", context, running);
    await d.page.setInputFiles("#file-upload-input", [fixture("noise-6mb.jpg")]);
    const outcome = await d.page.evaluate(
      async ({ appUrl }) => {
        const glue = await import(appUrl);
        const before = glue.image_list();
        glue.teardown();
        await new Promise((resolve) => setTimeout(resolve, 4000));
        return { before, after: glue.image_list(), files: glue.image_files().length };
      },
      { appUrl: APP_URL },
    );
    check(E, "S6-teardown", "a shrink that ends after the teardown adds nothing and raises no error", outcome.after === "[]" && outcome.files === 0 && noise(d.logs).length === 0 && d.logs.errors.length === 0, show({ noise: noise(d.logs).map((entry) => entry.text), errors: d.logs.errors, after: outcome.after, files: outcome.files }));
  } finally {
    await context.close();
  }
}

const SECTIONS = {
  wiring: wiringSection,
  intake: intakeSection,
  limits: limitsSection,
  paste: pasteSection,
  drop: dropSection,
  modal: modalSection,
  strip: stripSection,
  urls: urlsSection,
  park: parkSection,
  teardown: teardownSection,
};

async function main() {
  fs.mkdirSync(WORK, { recursive: true });
  await makeFixtures();
  const running = await startSite({ work: WORK, lang: "en" });
  try {
    const made = await fetch(`${running.oracle.base}/api/tasks`, {
      method: "POST",
      headers: { "content-type": "application/json" },
      body: JSON.stringify({ task_id: TASK_ID, prompt: "# Pictures", predefined_options: ["A", "B"], auto_resubmit_timeout: 0 }),
    });
    if (made.status !== 200 && made.status !== 201) throw new Error(`the oracle refused the task: ${made.status} ${await made.text()}`);
    for (const engine of ENGINES) {
      const browser = await playwright[engine].launch();
      // One old page and one Rust page serve the sections that compare, so that the oracle is not
      // asked for a page again and again. Each section clears the list before it starts.
      let shared = null;
      const getPair = async () => {
        shared = shared || (await pair(browser, running));
        return shared;
      };
      try {
        for (const [name, run] of Object.entries(SECTIONS)) {
          if (ONLY && !ONLY.split(",").includes(name)) continue;
          try {
            await run(engine, browser, running, getPair);
          } catch (error) {
            const first = String((error && error.stack) || error).split("\n").slice(0, 3).join(" | ");
            check(engine, `S6-${name}`, `the section ${name} ran to its end`, false, first);
          }
        }
      } finally {
        if (shared) await shared.context.close();
        await browser.close();
      }
    }
  } finally {
    running.stop();
  }
  results.push({
    engine: "all",
    row: "S6-i18n",
    name: "no comparison met a raw template of the Rust page",
    pass: templated === 0,
    detail: `${templated} comparisons met a text of the Rust page that still holds {{name}} or an ICU block`,
  });
  console.log(`${templated} comparisons met a raw template of the Rust page`);
  const failed = results.filter((item) => !item.pass);
  fs.writeFileSync(OUT, JSON.stringify({ version: VERSION, results }, null, 2));
  console.log(`\n${results.length - failed.length} of ${results.length} checks pass. Report: ${OUT}`);
  if (failed.length) process.exitCode = 1;
}

main().catch((error) => {
  console.error(error);
  process.exit(1);
});
