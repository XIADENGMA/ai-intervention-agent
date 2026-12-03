"""Node helpers for the tests that run the scripts of the VS Code panel.

The Rust cutover removed the Python code that this file tested. The settings manager script of the
page is gone, so its three tests and its harness went. The two helpers below stay because other test
files import them. The record is docs/rust-rewrite/cutover/tests-done-b.tsv.
"""

from __future__ import annotations

import shutil
import subprocess


def _node_available() -> bool:
    return shutil.which("node") is not None


def _run_node(script: str) -> str:
    proc = subprocess.run(
        ["node", "-e", script],
        capture_output=True,
        check=False,
        text=True,
        timeout=20,
    )
    if proc.returncode != 0:
        raise AssertionError(
            f"node exited {proc.returncode}\nstdout={proc.stdout!r}\nstderr={proc.stderr!r}"
        )
    return proc.stdout
