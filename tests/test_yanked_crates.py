"""The local yanked check fails closed and reads the registry cargo names."""

from __future__ import annotations

import http.client
import json
import threading
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path

import scripts.yanked_crates as yanked_crates


def _lock(name: str, version: str) -> str:
    return (
        "version = 4\n\n"
        "[[package]]\n"
        f'name = "{name}"\n'
        f'version = "{version}"\n'
        'source = "registry+https://github.com/rust-lang/crates.io-index"\n'
        'checksum = "00"\n'
    )


class _Index(BaseHTTPRequestHandler):
    routes: dict[str, tuple[int, str]] = {}

    def log_message(self, format: str, *args: object) -> None:
        return

    def do_GET(self) -> None:
        status, body = self.routes.get(self.path, (404, "missing"))
        payload = body.encode("utf-8")
        self.send_response(status)
        self.send_header("Content-Length", str(len(payload)))
        self.end_headers()
        self.wfile.write(payload)


_SERVER_THREADS: dict[int, threading.Thread] = {}


def _serve(routes: dict[str, tuple[int, str]]) -> tuple[ThreadingHTTPServer, str]:
    _Index.routes = routes
    server = ThreadingHTTPServer(("127.0.0.1", 0), _Index)
    thread = threading.Thread(target=server.serve_forever, daemon=True)
    thread.start()
    _SERVER_THREADS[id(server)] = thread
    host, port = server.server_address[:2]
    return server, f"http://{host}:{port}"


def _stop(server: ThreadingHTTPServer) -> None:
    server.shutdown()
    server.server_close()
    thread = _SERVER_THREADS.pop(id(server), None)
    if thread is not None:
        thread.join(timeout=5.0)


def _write_project(root: Path, registry: str, lock_text: str) -> Path:
    (root / ".cargo").mkdir()
    (root / ".cargo" / "config.toml").write_text(
        "\n".join(
            [
                "[source.crates-io]",
                'replace-with = "local"',
                "",
                "[source.local]",
                f'registry = "sparse+{registry}/"',
                "",
            ]
        ),
        encoding="utf-8",
    )
    lock = root / "Cargo.lock"
    lock.write_text(lock_text, encoding="utf-8")
    return lock


def test_index_path_matches_the_sparse_registry_layout() -> None:
    assert yanked_crates.index_path("a") == "1/a"
    assert yanked_crates.index_path("ab") == "2/ab"
    assert yanked_crates.index_path("abc") == "3/a/abc"
    assert yanked_crates.index_path("Serde") == "se/rd/serde"


def test_a_present_version_passes(tmp_path: Path) -> None:
    body = json.dumps({"vers": "1.0.0", "yanked": False}) + "\n"
    server, base = _serve({"/se/rd/serde": (200, body)})
    try:
        lock = _write_project(tmp_path, base, _lock("serde", "1.0.0"))
        code, lines = yanked_crates.check(lock, tmp_path)
    finally:
        _stop(server)
    assert code == 0
    assert lines == ["yanked-crates: PASS: 1 crates.io packages, 0 yanked"]
    assert all("error" not in line and "warning" not in line for line in lines)


def test_a_yanked_version_fails(tmp_path: Path) -> None:
    body = json.dumps({"vers": "1.0.229", "yanked": True}) + "\n"
    server, base = _serve({"/se/rd/serde": (200, body)})
    try:
        lock = _write_project(tmp_path, base, _lock("serde", "1.0.229"))
        code, lines = yanked_crates.check(lock, tmp_path)
    finally:
        _stop(server)
    assert code == 1
    assert lines == ["yanked-crates: FAIL: serde 1.0.229 is yanked"]


def test_a_failed_index_read_fails(tmp_path: Path, monkeypatch) -> None:
    server, base = _serve({"/se/rd/serde": (500, "no")})
    monkeypatch.setattr(yanked_crates, "FETCH_ATTEMPTS", 1)
    monkeypatch.setattr(yanked_crates, "WORKERS", 1)
    try:
        lock = _write_project(tmp_path, base, _lock("serde", "1.0.0"))
        code, lines = yanked_crates.check(lock, tmp_path)
    finally:
        _stop(server)
    assert code == 1
    assert lines and lines[0].startswith("yanked-crates: FAIL: serde:")


def test_read_crate_retries_an_incomplete_read(monkeypatch) -> None:
    hits = {"n": 0}

    def flaky_fetch(url: str) -> str:
        hits["n"] += 1
        if hits["n"] == 1:
            raise http.client.IncompleteRead(b"partial")
        assert "example.test" in url
        return "body"

    monkeypatch.setattr(yanked_crates, "_fetch", flaky_fetch)
    monkeypatch.setattr(yanked_crates, "FETCH_ATTEMPTS", 2)
    assert yanked_crates.read_crate("http://example.test", "serde") == "body"
    assert hits["n"] == 2


def test_a_missing_version_fails(tmp_path: Path) -> None:
    body = json.dumps({"vers": "1.0.0", "yanked": False}) + "\n"
    server, base = _serve({"/se/rd/serde": (200, body)})
    try:
        lock = _write_project(tmp_path, base, _lock("serde", "9.9.9"))
        code, lines = yanked_crates.check(lock, tmp_path)
    finally:
        _stop(server)
    assert code == 1
    assert lines == ["yanked-crates: FAIL: serde 9.9.9 is not in the index"]


def test_a_replacement_split_across_config_files_is_used(tmp_path: Path) -> None:
    body = json.dumps({"vers": "1.0.0", "yanked": False}) + "\n"
    server, base = _serve({"/se/rd/serde": (200, body)})
    home = tmp_path / "cargo-home"
    project = tmp_path / "project"
    home.mkdir()
    project.mkdir()
    (home / "config.toml").write_text(
        '[source.crates-io]\nreplace-with = "local"\n',
        encoding="utf-8",
    )
    (project / ".cargo").mkdir()
    (project / ".cargo" / "config.toml").write_text(
        f'[source.local]\nregistry = "sparse+{base}/"\n',
        encoding="utf-8",
    )
    lock = project / "Cargo.lock"
    lock.write_text(_lock("serde", "1.0.0"), encoding="utf-8")
    previous = yanked_crates.os.environ.get("CARGO_HOME")
    yanked_crates.os.environ["CARGO_HOME"] = str(home)
    try:
        code, lines = yanked_crates.check(lock, project)
    finally:
        if previous is None:
            yanked_crates.os.environ.pop("CARGO_HOME", None)
        else:
            yanked_crates.os.environ["CARGO_HOME"] = previous
        _stop(server)
    assert code == 0
    assert lines == ["yanked-crates: PASS: 1 crates.io packages, 0 yanked"]


def test_a_git_registry_replacement_fails_before_fetch(tmp_path: Path) -> None:
    (tmp_path / ".cargo").mkdir()
    (tmp_path / ".cargo" / "config.toml").write_text(
        "\n".join(
            [
                "[source.crates-io]",
                'replace-with = "gitmirror"',
                "",
                "[source.gitmirror]",
                'registry = "https://github.com/rust-lang/crates.io-index"',
                "",
            ]
        ),
        encoding="utf-8",
    )
    try:
        yanked_crates.index_base(tmp_path)
    except ValueError as exc:
        assert "not a sparse index" in str(exc)
    else:
        raise AssertionError("git registry replacement was accepted")


def test_the_local_gate_runs_the_bounded_yanked_check() -> None:
    root = Path(yanked_crates.__file__).resolve().parents[1]
    makefile = (root / "Makefile").read_text(encoding="utf-8")
    recipe = makefile.split("\ndependency-audit:\n", 1)[1].split("\n\n", 1)[0]
    assert "cargo audit --no-yanked" in recipe
    assert "scripts/yanked_crates.py" in recipe
    release = (root / ".github" / "workflows" / "release.yml").read_text(
        encoding="utf-8"
    )
    assert "cargo-audit audit" in release
    assert "cargo audit --no-yanked" not in release
