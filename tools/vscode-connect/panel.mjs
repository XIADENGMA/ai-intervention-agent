// A panel in a browser, wired the way VS Code wires it.
//
// `openPanel` starts the real extension against a server through the webview-origin proxy, asks
// the real `WebviewProvider` for its HTML with `resolveWebviewView`, serves that HTML from the
// static server, and opens it in Playwright. The page finds a stub of `acquireVsCodeApi`: what
// the page posts goes to the real provider (`_handleMessage`), and what the provider posts goes
// to the page as a `message` event. Both directions are recorded.
//
// What the harness plays: the part of VS Code between the provider and the page. The provider,
// the page and the server are the real ones.

import path from "node:path";

import { EXT_DIR } from "./lib.mjs";
import { startExtension } from "./ext.mjs";
import { startStatic, startWebviewProxy } from "./proxy.mjs";

// Runs before any script of the page. The real `acquireVsCodeApi` hands out one object and
// refuses a second call, so the stub does the same.
const INIT_SCRIPT = `
(() => {
  let acquired = false;
  let state;
  window.__aiiaPosted = [];
  window.acquireVsCodeApi = () => {
    if (acquired) throw new Error('An instance of the VS Code API has already been acquired');
    acquired = true;
    return {
      postMessage(message) {
        const copy = JSON.parse(JSON.stringify(message === undefined ? null : message));
        window.__aiiaPosted.push(copy);
        if (typeof window.__aiiaToHost === 'function') window.__aiiaToHost(JSON.stringify(copy));
      },
      getState() { return state; },
      setState(next) { state = next; return next; },
    };
  };
})();
`;

const disposable = () => ({ dispose() {} });

// Returns the handle of the panel:
//   page: the Playwright page;
//   host: the handle of `startExtension` (state, events(), provider());
//   proxy, static: the two helper servers, with their records;
//   posted: every message that the page posted, in order, as { at, message };
//   received: every message that the provider posted to the page;
//   send(message): deliver a host message to the page, as VS Code does;
//   ready: resolves when the provider has seen the `ready` message of the page;
//   close(): close the page.
export async function openPanel({ story, browser, server, buildDir, language = "en", clipboard = "", name = "panel" }) {
  const staticSite = await startStatic({ story });
  const proxy = await startWebviewProxy({ story, upstream: server.base, pageOrigin: staticSite.origin });
  const host = await startExtension({ buildDir, serverUrl: proxy.origin, language, clipboard });
  story.logSource("extension log", () => host.lines().join("\n"));
  story.onClose(() => host.stop());

  const context = await browser.newContext({ viewport: { width: 520, height: 900 }, locale: "en-US" });
  story.onClose(() => context.close());
  const page = await context.newPage();
  const browserLog = [];
  story.logSource("browser console", () => browserLog.join("\n"));
  page.on("console", (message) => browserLog.push(`[${message.type()}] ${message.text()}`));
  page.on("pageerror", (error) => browserLog.push(`[pageerror] ${error.message}`));
  page.on("requestfailed", (request) => browserLog.push(`[requestfailed] ${request.method()} ${request.url()} ${request.failure()?.errorText}`));

  const posted = [];
  const received = [];
  const handlers = [];
  const visibility = [];
  let readyResolve;
  const ready = new Promise((resolve) => {
    readyResolve = resolve;
  });

  await page.exposeFunction("__aiiaToHost", (json) => {
    const message = JSON.parse(json);
    posted.push({ at: Date.now(), message });
    if (message && message.type === "ready") readyResolve();
    for (const handler of handlers) handler(message);
  });
  await page.addInitScript(INIT_SCRIPT);

  const send = async (message) => {
    received.push({ at: Date.now(), message });
    try {
      await page.evaluate((payload) => window.dispatchEvent(new MessageEvent("message", { data: payload })), message);
      return true;
    } catch (error) {
      browserLog.push(`[harness] a message to the page failed: ${error.message}`);
      return false;
    }
  };

  let htmlResolve;
  const htmlSeen = new Promise((resolve) => {
    htmlResolve = resolve;
  });
  const webview = {
    cspSource: staticSite.origin,
    options: {},
    asWebviewUri: (uri) => ({
      toString: () => `${staticSite.origin}/ext/${path.relative(EXT_DIR, uri.fsPath).split(path.sep).join("/")}`,
    }),
    onDidReceiveMessage(listener) {
      handlers.push(listener);
      return disposable();
    },
    postMessage: send,
    set html(value) {
      this._html = value;
      htmlResolve(value);
    },
    get html() {
      return this._html;
    },
  };
  const view = {
    webview,
    visible: true,
    onDidChangeVisibility(listener) {
      visibility.push(listener);
      return disposable();
    },
    onDidDispose() {
      return disposable();
    },
    show() {},
  };

  const provider = host.provider();
  if (!provider) throw new Error("the extension did not register its webview view provider");
  await provider.resolveWebviewView(view);
  const html = await htmlSeen;
  const url = staticSite.addPage(name, html);
  await page.goto(url, { waitUntil: "domcontentloaded" });

  return {
    page,
    host,
    proxy,
    static: staticSite,
    posted,
    received,
    html,
    url,
    ready,
    send,
    log: browserLog,
    // VS Code tells the provider when the view is shown or hidden.
    setVisible: (visible) => {
      view.visible = visible;
      for (const listener of visibility) listener();
    },
    messages: (type) => posted.filter((entry) => entry.message && entry.message.type === type).map((entry) => entry.message),
    close: () => context.close(),
  };
}
