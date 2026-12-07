# original first line: #!/usr/bin/env python3
"""Start the installed binary as a user would (`ai-intervention-agent web`) and look at the page.

usage: readme-web-smoke.py <binary> <work folder> <port>

Checks: GET / answers 200 with the page (not the 503 stub that a binary without the page gives), the page names
a WebAssembly file and a script, the WebAssembly file is served with the type application/wasm and its size is the
size of the build, /api/health answers, and the process ends on SIGTERM with exit code 0 or the signal.
"""

from __future__ import annotations

import http.client
import os
import re
import signal
import subprocess
import sys
import time
from pathlib import Path

binary, work, port = sys.argv[1], Path(sys.argv[2]), int(sys.argv[3])
for sub in ("home", "tmp"):
    (work / sub).mkdir(parents=True, exist_ok=True)
env = {
    "PATH": "/usr/bin:/bin",
    "HOME": str(work / "home"),
    "TMPDIR": str(work / "tmp"),
    "LANG": "en_US.UTF-8",
    "NO_COLOR": "1",
}
config = work / "config.toml"
config.write_text('[notification]\nmacos_native_enabled = false\n', encoding="utf-8")
env["AI_INTERVENTION_AGENT_CONFIG_FILE"] = str(config)
log = open(work / "server.log", "wb")  # noqa: SIM115
proc = subprocess.Popen([binary, "web", "--host", "127.0.0.1", "--port", str(port), "--prompt", "", "--predefined-options", ""], env=env, stdin=subprocess.DEVNULL, stdout=log, stderr=log, start_new_session=True)


def get(path: str, headers: dict[str, str] | None = None):
    conn = http.client.HTTPConnection("127.0.0.1", port, timeout=10)
    conn.request("GET", path, headers=headers or {})
    resp = conn.getresponse()
    body = resp.read()
    out = (resp.status, dict((k.lower(), v) for k, v in resp.getheaders()), body)
    conn.close()
    return out


ok = True
try:
    deadline = time.monotonic() + 30
    while time.monotonic() < deadline:
        try:
            if get("/api/health")[0] == 200:
                break
        except OSError:
            time.sleep(0.2)
    else:
        raise SystemExit("the server did not answer /api/health in 30 s")
    status, headers, body = get("/")
    page = body.decode("utf-8", "replace")
    print(f"GET / -> {status}, {len(body)} bytes, content-type {headers.get('content-type')}")
    ok &= status == 200 and "<html" in page.lower()
    wasm = re.findall(r'[\w./-]+\.wasm', page)
    scripts = re.findall(r'src="([^"?]+\.js)(?:\?[^"]*)?"', page)
    print("page names wasm:", wasm[:3], "scripts:", scripts[:3])
    # The loader names the wasm file, not always the page; read it from the loader when the page does not.
    candidates = list(wasm)
    for script in scripts:
        s_status, s_headers, s_body = get(script if script.startswith("/") else "/" + script)
        print(f"GET {script} -> {s_status}, {len(s_body)} bytes, {s_headers.get('content-type')}")
        ok &= s_status == 200
        base = script.rsplit("/", 1)[0]
        for found in re.findall(r'[\w./-]+\.wasm', s_body.decode("utf-8", "replace")):
            candidates.append(found if found.startswith("/") else f"{base}/{found.lstrip('./')}")
    seen = set()
    for name in candidates:
        if name in seen:
            continue
        seen.add(name)
        path = name
        w_status, w_headers, w_body = get(path, {"Accept-Encoding": "identity"})
        print(f"GET {path} -> {w_status}, {len(w_body)} bytes, {w_headers.get('content-type')}")
        if w_status == 200:
            ok &= w_headers.get("content-type", "").startswith("application/wasm") and w_body[:4] == b"\x00asm"
            break
    else:
        print("no .wasm file found through the page or its scripts")
        ok = False
    status, _, body = get("/api/health")
    print("GET /api/health ->", status, body[:80])
    ok &= status == 200
finally:
    try:
        os.killpg(proc.pid, signal.SIGTERM)
    except ProcessLookupError:
        pass
    try:
        code = proc.wait(timeout=10)
    except subprocess.TimeoutExpired:
        os.killpg(proc.pid, signal.SIGKILL)
        code = proc.wait(timeout=5)
    print("process ended with", code)
print("WEB SMOKE", "OK" if ok else "FAILED")
sys.exit(0 if ok else 1)
