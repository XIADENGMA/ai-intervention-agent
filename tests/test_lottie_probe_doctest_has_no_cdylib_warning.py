"""The Lottie parity probe must not make `cargo test --doc` print the cdylib warning.

`aiia-lottie-probe` is a wasm32 `cdylib`. A cdylib-only library makes cargo print
`warning: doc tests are not supported for crate type(s) cdylib`. The page crate
already ships `rlib` beside `cdylib` so host tests can run. The probe uses the
same pair so a workspace doctest log stays clean.
"""

from __future__ import annotations

import subprocess
import tomllib
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parents[1]
PROBE_TOML = REPO_ROOT / "tools" / "lottie-parity" / "probe" / "Cargo.toml"


def test_probe_lib_ships_rlib_beside_cdylib() -> None:
    manifest = tomllib.loads(PROBE_TOML.read_text(encoding="utf-8"))
    crate_type = manifest["lib"]["crate-type"]
    assert "cdylib" in crate_type
    assert "rlib" in crate_type


def test_probe_doctest_run_prints_no_cdylib_warning() -> None:
    proc = subprocess.run(
        ["cargo", "test", "-p", "aiia-lottie-probe", "--doc"],
        cwd=REPO_ROOT,
        check=False,
        capture_output=True,
        text=True,
    )
    combined = proc.stdout + proc.stderr
    assert proc.returncode == 0, combined
    assert "doc tests are not supported" not in combined
    assert "warning:" not in combined
