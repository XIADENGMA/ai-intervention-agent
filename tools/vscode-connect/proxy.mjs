// The two small servers that a panel in a browser needs.
//
// `startStatic` plays the part of VS Code for the files of the extension: it serves `/ext/<file>`
// from `packages/vscode` and the panel HTML that `webview.ts` built, under a path of its own for
// each panel. The page origin is therefore the origin of this server.
//
// `startWebviewProxy` stands between the page and the Web UI server. A real panel runs at
// `vscode-webview://<id>`, and a browser cannot open that scheme. The proxy makes the traffic of
// the page look like the traffic of a panel, so that the server decides CORS for the real origin
// and the browser enforces the answer:
//   - `Origin: http://127.0.0.1:<page port>` becomes `Origin: vscode-webview://<id>` on its way
//     to the server;
//   - `Access-Control-Allow-Origin: vscode-webview://<id>` becomes the page origin on its way
//     back, so that the browser accepts the answer exactly when the server allowed the panel;
//   - `Sec-Fetch-Site: same-site` becomes `cross-site`, which is what a panel sends;
//   - `Host` is the one of the server, and `Referer` is dropped, because a panel sends none.
// Nothing else changes. Preflight requests of the browser pass through like any other request.
// Every exchange is written down, so that a check can compare what the server saw and said.

import http from "node:http";
import fs from "node:fs";
import path from "node:path";

import { EXT_DIR, WEBVIEW_ORIGIN } from "./lib.mjs";

const MIME = {
  ".html": "text/html; charset=utf-8",
  ".js": "text/javascript; charset=utf-8",
  ".mjs": "text/javascript; charset=utf-8",
  ".css": "text/css; charset=utf-8",
  ".json": "application/json; charset=utf-8",
  ".svg": "image/svg+xml",
  ".png": "image/png",
  ".woff2": "font/woff2",
  ".woff": "font/woff",
  ".ttf": "font/ttf",
  ".wasm": "application/wasm",
  ".map": "application/json",
};

function listen(server) {
  return new Promise((resolve, reject) => {
    server.once("error", reject);
    server.listen(0, "127.0.0.1", () => resolve(server.address().port));
  });
}

function closeServer(server) {
  return new Promise((resolve) => {
    server.close(() => resolve());
    server.closeAllConnections();
  });
}

// ---- the static server ---------------------------------------------------------------------

// Returns { origin, port, served, addPage(name, html) }.
// `addPage` returns the URL of the page. `served` lists every request with its status, so that a
// check can say that the page asked for no file that is missing.
export async function startStatic({ story, root = EXT_DIR }) {
  const pages = new Map();
  const served = [];
  const realRoot = fs.realpathSync(root);
  const server = http.createServer((req, res) => {
    const url = new URL(req.url, "http://static.invalid");
    let status = 404;
    let headers = { "content-type": "text/plain; charset=utf-8", "cache-control": "no-store" };
    let body = "not found";
    if (req.method !== "GET" && req.method !== "HEAD") {
      status = 405;
      body = "method not allowed";
    } else if (pages.has(url.pathname)) {
      status = 200;
      headers = { "content-type": MIME[".html"], "cache-control": "no-store" };
      body = pages.get(url.pathname);
    } else if (url.pathname.startsWith("/ext/")) {
      const relative = decodeURIComponent(url.pathname.slice("/ext/".length));
      const file = path.resolve(realRoot, relative);
      if ((file === realRoot || file.startsWith(realRoot + path.sep)) && fs.existsSync(file) && fs.statSync(file).isFile()) {
        status = 200;
        headers = {
          "content-type": MIME[path.extname(file).toLowerCase()] || "application/octet-stream",
          "cache-control": "no-store",
        };
        body = fs.readFileSync(file);
      }
    }
    served.push({ method: req.method, path: url.pathname, status });
    res.writeHead(status, { ...headers, "content-length": Buffer.byteLength(body) });
    res.end(req.method === "HEAD" ? undefined : body);
  });
  const port = await listen(server);
  story.onClose(() => closeServer(server));
  const origin = `http://127.0.0.1:${port}`;
  return {
    origin,
    port,
    served,
    addPage(name, html) {
      const route = `/panel/${name}.html`;
      pages.set(route, html);
      return `${origin}${route}`;
    },
  };
}

// ---- the webview-origin proxy --------------------------------------------------------------

const HOP_BY_HOP = new Set(["connection", "keep-alive", "proxy-connection", "transfer-encoding", "upgrade", "te", "trailer"]);

// What a multipart body holds, without the bytes: the name, file name, content type and size of
// each part. Enough to say what a submit carried.
function multipartParts(contentType, buffer) {
  const match = /boundary=(?:"([^"]+)"|([^;]+))/i.exec(contentType || "");
  if (!match) return null;
  const boundary = `--${match[1] || match[2]}`;
  const text = buffer.toString("latin1");
  const parts = [];
  for (const chunk of text.split(boundary).slice(1)) {
    if (chunk.startsWith("--")) break;
    const split = chunk.indexOf("\r\n\r\n");
    if (split < 0) continue;
    const head = chunk.slice(0, split);
    const value = chunk.slice(split + 4, chunk.length - 2);
    const name = /name="([^"]*)"/.exec(head);
    const file = /filename="([^"]*)"/.exec(head);
    const type = /content-type:\s*([^\r\n]+)/i.exec(head);
    parts.push({
      name: name ? name[1] : "",
      filename: file ? file[1] : undefined,
      type: type ? type[1] : undefined,
      size: Buffer.byteLength(value, "latin1"),
      text: file ? undefined : Buffer.from(value, "latin1").toString("utf8"),
    });
  }
  return parts;
}

// Returns { origin, port, exchanges, clear() }.
//   upstream: the base URL of the Web UI server.
//   pageOrigin: the origin of the static server, which is the origin of the page.
// Each exchange is { n, method, path, kind, request, response, status, parts, bodyText }:
//   `request` holds the headers that the server received, `response` those that it sent, before
//   the proxy changed `Access-Control-Allow-Origin` for the browser. `kind` is "preflight" for an
//   `OPTIONS` request with `Access-Control-Request-Method`, "stream" for `/api/events`, and
//   "request" otherwise. `status` is `null` while the request waits for the server, then the
//   status code. It is "abandoned" when the browser dropped the request first, and "error: ..."
//   when the server could not be reached.
export async function startWebviewProxy({ story, upstream, pageOrigin, webviewOrigin = WEBVIEW_ORIGIN }) {
  const target = new URL(upstream);
  const exchanges = [];
  let counter = 0;
  const agent = new http.Agent({ keepAlive: false });
  const server = http.createServer((req, res) => {
    const headers = {};
    for (const [name, value] of Object.entries(req.headers)) {
      if (!HOP_BY_HOP.has(name)) headers[name] = value;
    }
    // A request of the page carries the page origin, or, for an image, a `Sec-Fetch-Site` that
    // says the browser found the proxy near the page. The extension host sends neither.
    const fetchSite = headers["sec-fetch-site"];
    const swapped = headers.origin === pageOrigin || fetchSite === "same-site" || fetchSite === "same-origin";
    if (swapped) {
      if (headers.origin === pageOrigin) headers.origin = webviewOrigin;
      headers["sec-fetch-site"] = "cross-site";
      delete headers.referer;
    }
    headers.host = target.host;
    headers.connection = "close";
    const exchange = {
      n: (counter += 1),
      method: req.method,
      path: req.url,
      kind: "request",
      swapped,
      request: headers,
      response: null,
      status: null,
      parts: null,
      bodyText: null,
    };
    if (req.method === "OPTIONS" && headers["access-control-request-method"]) exchange.kind = "preflight";
    if (req.url.startsWith("/api/events")) exchange.kind = "stream";
    exchanges.push(exchange);
    // The browser may drop a request before the server answers: a page that gave up on a slow
    // poll, or a page that closed. Such a request has no answer to judge, so the record says
    // "abandoned" and not "error". The close is seen here, before `outgoing.destroy()` makes the
    // upstream request fail with its own error.
    let outgoing = null;
    res.on("close", () => {
      if (exchange.status === null) exchange.status = "abandoned";
      if (outgoing) outgoing.destroy();
    });
    const chunks = [];
    req.on("data", (chunk) => chunks.push(chunk));
    req.on("end", () => {
      if (exchange.status === "abandoned") return;
      const body = Buffer.concat(chunks);
      const contentType = headers["content-type"] || "";
      if (/^multipart\//i.test(contentType)) exchange.parts = multipartParts(contentType, body);
      else if (body.length > 0) exchange.bodyText = body.toString("utf8").slice(0, 4000);
      outgoing = http.request(
        { host: target.hostname, port: target.port, path: req.url, method: req.method, headers, agent },
        (incoming) => {
          exchange.status = incoming.statusCode;
          exchange.response = { ...incoming.headers };
          const back = {};
          for (const [name, value] of Object.entries(incoming.headers)) {
            if (!HOP_BY_HOP.has(name)) back[name] = value;
          }
          if (swapped && back["access-control-allow-origin"] === webviewOrigin) {
            back["access-control-allow-origin"] = pageOrigin;
          }
          res.writeHead(incoming.statusCode, back);
          res.flushHeaders();
          incoming.pipe(res);
          incoming.on("error", () => res.destroy());
        },
      );
      outgoing.on("error", (error) => {
        if (exchange.status !== "abandoned") exchange.status = `error: ${error.message}`;
        if (!res.headersSent) res.writeHead(502, { "content-type": "text/plain" });
        res.end(`proxy error: ${error.message}`);
      });
      outgoing.end(body);
    });
  });
  const port = await listen(server);
  story.onClose(() => closeServer(server));
  return {
    origin: `http://127.0.0.1:${port}`,
    port,
    exchanges,
    clear() {
      exchanges.length = 0;
    },
  };
}
