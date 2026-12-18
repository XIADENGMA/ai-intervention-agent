"""The proxy of the browser scripts gives the worker the offline page of the Rust server, not the one of the oracle.

`startProxy(backend, { serveProduct: true })` of `tools/ui-dev/lib.mjs` stands in front of the Python oracle.
It answers `/static/` and the install files from this checkout. It sent `/offline.html` on to the oracle, which has
the old page (no animation). The worker that a Rust page installs through that proxy kept the old page, so the
checks of H-03 in `s8_notify.mjs` that look for the animation of the offline page found none: three failures in
each engine, the first run on a clean oracle. (An earlier run had passed because the worktree of the oracle held
a copy of the new page. `test_browser_oracle_must_be_the_tag_as_it_is_r1129.py` makes that loud now.)

The proxy now takes `/offline.html` from a Rust server (`currentOfflinePage`): the bytes and the headers, one
time for each process. Where no Rust server starts (no binary, or a page without a CSP nonce) the oracle answers
as before. These tests run the proxy with Node. The Rust server is a small script that says what the real one
says for `/api/health` and `/offline.html`, so the tests need no build.
"""

from __future__ import annotations

import json
import os
import shutil
import stat
import subprocess
import sys
from pathlib import Path

import pytest

ROOT = Path(__file__).resolve().parents[1]
README = ROOT / "tools" / "ui-dev" / "README.md"

NODE = shutil.which("node")
pytestmark = [
    pytest.mark.skipif(NODE is None, reason="Node is not installed"),
    pytest.mark.skipif(
        sys.platform == "win32", reason="the fake binary of this test has a shebang"
    ),
]

PAGE = (
    "<!doctype html><title>Offline</title><p>the offline page of the Rust server</p>\n"
)
CSP_WITH_NONCE = "default-src 'self'; script-src 'nonce-Zm9vYmFy'; img-src 'self' data:"
CSP_WITHOUT_NONCE = "default-src 'self'; script-src 'self'"

# A stand-in for `ai-intervention-agent web --port N`. `startRust` polls /api/health, then the proxy reads
# /offline.html. The file `mode` next to the script picks the CSP header, and `launches` counts the starts.
# `startRust` gives the process a short environment, so the texts are written into the script.
FAKE_SERVER = r"""#!/usr/bin/env node
const fs = require("node:fs");
const http = require("node:http");
const path = require("node:path");
const here = path.dirname(__filename);
const port = Number(process.argv[process.argv.indexOf("--port") + 1]);
fs.appendFileSync(path.join(here, "launches"), "start\n");
fs.writeFileSync(path.join(here, "home"), process.env.HOME || "");
const mode = fs.readFileSync(path.join(here, "mode"), "utf8").trim();
const csp = mode === "nonce" ? __CSP_NONCE__ : __CSP_PLAIN__;
http
  .createServer((req, res) => {
    if (req.url === "/api/health") {
      res.writeHead(200, { "content-type": "application/json" });
      res.end("{}");
      return;
    }
    if (req.url === "/offline.html") {
      res.writeHead(200, {
        "content-type": "text/html; charset=utf-8",
        "content-security-policy": csp,
        "cache-control": "no-cache",
        "x-fake-rust": "yes",
      });
      res.end(__PAGE__);
      return;
    }
    res.writeHead(404);
    res.end();
  })
  .listen(port, "127.0.0.1");
"""

# What the test script does: a backend that stands for the oracle, the proxy in front of it, and four requests.
PROBE = r"""
import http from "node:http";
import { startProxy } from "./tools/ui-dev/lib.mjs";
const backend = http.createServer((req, res) => {
  res.writeHead(200, { "content-type": "text/plain" });
  res.end(`oracle:${req.method}:${req.url}`);
});
await new Promise((resolve) => backend.listen(0, "127.0.0.1", resolve));
const proxy = await startProxy({ port: backend.address().port }, { serveWasm: false, serveProduct: process.argv[1] === "product" });
const out = {};
for (const [name, route, method] of [
  ["first", "/offline.html", "GET"],
  ["second", "/offline.html", "GET"],
  ["head", "/offline.html", "HEAD"],
  ["other", "/other.html", "GET"],
]) {
  const response = await fetch(`${proxy.base}${route}`, { method });
  out[name] = {
    status: response.status,
    text: await response.text(),
    csp: response.headers.get("content-security-policy"),
    cache: response.headers.get("cache-control"),
    fake: response.headers.get("x-fake-rust"),
    length: response.headers.get("content-length"),
    encoding: response.headers.get("content-encoding"),
  };
}
console.log(JSON.stringify(out));
// The scratch folder of the Rust server is removed in the background when the server has stopped.
await new Promise((resolve) => setTimeout(resolve, 500));
proxy.close();
backend.close();
process.exit(0);
"""


def run_probe(
    tmp_path: Path,
    *,
    mode: str,
    product: bool,
    binary: Path | None,
    temp_dir: Path | None = None,
):
    """Run the probe. Returns (answers, number of starts of the fake Rust server).

    `temp_dir` becomes the temp folder of the Node process (`TMPDIR`), the folder that `os.tmpdir()` names.
    """
    assert NODE is not None
    fake_dir = tmp_path / "fake"
    fake_dir.mkdir(exist_ok=True)
    fake = fake_dir / "ai-intervention-agent"
    fake.write_text(
        FAKE_SERVER.replace("__CSP_NONCE__", json.dumps(CSP_WITH_NONCE))
        .replace("__CSP_PLAIN__", json.dumps(CSP_WITHOUT_NONCE))
        .replace("__PAGE__", json.dumps(PAGE)),
        encoding="utf-8",
    )
    fake.chmod(fake.stat().st_mode | stat.S_IXUSR)
    (fake_dir / "mode").write_text(mode, encoding="utf-8")
    result = subprocess.run(
        [
            NODE,
            "--input-type=module",
            "-e",
            PROBE,
            "product" if product else "plain",
        ],
        cwd=ROOT,
        capture_output=True,
        text=True,
        timeout=60,
        check=False,
        env={
            **os.environ,
            "AIIA_RUST_BINARY": str(binary if binary is not None else fake),
            **({"TMPDIR": str(temp_dir)} if temp_dir is not None else {}),
        },
    )
    assert result.returncode == 0, result.stderr
    launches = fake_dir / "launches"
    count = len(launches.read_text().splitlines()) if launches.exists() else 0
    return json.loads(result.stdout.strip().splitlines()[-1]), count


def test_the_worker_gets_the_page_and_the_headers_of_the_rust_server(
    tmp_path: Path,
) -> None:
    answers, launches = run_probe(tmp_path, mode="nonce", product=True, binary=None)
    for name in ("first", "second"):
        got = answers[name]
        assert got["status"] == 200
        assert got["text"] == PAGE
        assert got["csp"] == CSP_WITH_NONCE
        assert got["cache"] == "no-cache"
        assert got["fake"] == "yes"
        assert got["length"] == str(len(PAGE.encode()))
        assert got["encoding"] is None
    assert answers["head"]["status"] == 200
    assert answers["head"]["text"] == ""
    assert answers["head"]["csp"] == CSP_WITH_NONCE
    assert answers["head"]["length"] == str(len(PAGE.encode()))
    assert launches == 1, "the Rust server starts once for each process"


def test_every_other_path_still_goes_to_the_oracle(tmp_path: Path) -> None:
    answers, _ = run_probe(tmp_path, mode="nonce", product=True, binary=None)
    assert answers["other"]["text"] == "oracle:GET:/other.html"
    assert answers["other"]["fake"] is None


def test_a_proxy_for_the_old_page_leaves_the_offline_page_to_the_oracle(
    tmp_path: Path,
) -> None:
    answers, launches = run_probe(tmp_path, mode="nonce", product=False, binary=None)
    assert answers["first"]["text"] == "oracle:GET:/offline.html"
    assert answers["head"]["status"] == 200
    assert launches == 0, "no Rust server starts for a proxy of the old page"


def test_without_a_binary_the_oracle_answers(tmp_path: Path) -> None:
    answers, _ = run_probe(
        tmp_path,
        mode="nonce",
        product=True,
        binary=tmp_path / "no-such-binary",
    )
    assert answers["first"]["text"] == "oracle:GET:/offline.html"
    assert answers["first"]["fake"] is None


def test_a_page_without_a_csp_nonce_is_not_taken(tmp_path: Path) -> None:
    """The nonce in the header belongs to the markup. A header without one means that something is wrong."""
    answers, launches = run_probe(tmp_path, mode="plain", product=True, binary=None)
    assert answers["first"]["text"] == "oracle:GET:/offline.html"
    assert launches >= 1


def test_the_rust_server_works_in_the_temp_folder_of_the_machine(
    tmp_path: Path,
) -> None:
    """`/private/tmp` exists on macOS only.

    The first version of `currentOfflinePage` made its scratch folder there. On Linux the folder could not be
    made, the proxy fell back to the oracle, and two tests of this file failed in CI while they passed on the
    Mac of the author. The folder is in `os.tmpdir()` now, and it is removed when the server has stopped.
    """
    machine_temp = tmp_path / "machine-temp"
    machine_temp.mkdir()
    answers, launches = run_probe(
        tmp_path, mode="nonce", product=True, binary=None, temp_dir=machine_temp
    )
    assert answers["first"]["fake"] == "yes", "the page came from the Rust server"
    assert launches == 1
    home = Path((tmp_path / "fake" / "home").read_text(encoding="utf-8"))
    assert machine_temp.resolve() in home.resolve().parents, (
        f"the scratch folder of the Rust server is not in the temp folder: {home}"
    )
    assert list(machine_temp.iterdir()) == [], "the scratch folder is removed after use"


def test_the_readme_says_where_the_offline_page_comes_from() -> None:
    text = README.read_text(encoding="utf-8")
    assert "`/offline.html` as a Rust server sends it" in text
    assert "currentOfflinePage()" in text
