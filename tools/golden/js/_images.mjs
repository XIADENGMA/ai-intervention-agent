// Pieces that the recorders of the picture upload share: the `t` that writes a message as text,
// the flush of the promise queue, and the loader of `image-upload.js`.

import fs from "node:fs";
import path from "node:path";
import vm from "node:vm";
import { PAGE_JS } from "./_ui.mjs";

export const UPLOAD = path.join(PAGE_JS, "image-upload.js");
export const VALIDATION = path.join(PAGE_JS, "validation-utils.js");
export const DOM_SECURITY = path.join(PAGE_JS, "dom-security.js");

const sources = new Map();
const read = (file) => {
  if (!sources.has(file)) sources.set(file, fs.readFileSync(file, "utf8"));
  return sources.get(file);
};

// The `t` of the recorders: `key{name=value,...}` with the names in order, so that a replay builds
// the same text from its own key and arguments.
export const say = (key, params) =>
  key +
  (params !== null && typeof params === "object"
    ? `{${Object.keys(params)
        .sort()
        .map((name) => `${name}=${String(params[name])}`)
        .join(",")}}`
    : "");

// Lets every promise reaction that is ready run, and the ones they start.
export const settle = async () => {
  for (let i = 0; i < 40; i += 1) await Promise.resolve();
};

// Runs the named page scripts, in order, in the context of `sandbox`.
export function loadScripts(sandbox, files) {
  sandbox.window = sandbox;
  sandbox.globalThis = sandbox;
  const context = vm.createContext(sandbox);
  for (const file of files) vm.runInContext(read(file), context, { filename: file });
  return { context, run: (code) => vm.runInContext(code, context) };
}

export const stamp = 1_700_000_000_000;
