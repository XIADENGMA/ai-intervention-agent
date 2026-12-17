"""The oracle of the browser tests says the version of the Rust program that it is compared with.

The Python oracle reads its number from the installed package and, when no package says it, from the
`pyproject.toml` of its folder, which holds 1.9.2. The Rust program says what its `Cargo.toml` says. Both
pages show the number in the title of the link to GitHub in the settings dialog. On the first run after the
bump to 2.0.0 the browser suite showed it: 19 checks of `s9_settings` failed in Chromium (the text of the
dialog, `1.9.2` against `2.0.0`, and the screenshots of the dialog, which differ in the pixels of the number).

`startOracle` of `tools/ui-dev/lib.mjs` now puts a package record on the `PYTHONPATH` of the oracle. The record
says that the oracle is installed as the version that `<binary> --version` prints. The code of the oracle is
not touched. These tests run the two helpers with Node and read the record with `importlib.metadata`, the
reader that the oracle uses.
"""

from __future__ import annotations

import importlib.metadata
import os
import re
import shutil
import subprocess
import sys
from pathlib import Path

import pytest

ROOT = Path(__file__).resolve().parents[1]
LIB = ROOT / "tools" / "ui-dev" / "lib.mjs"
README = ROOT / "tools" / "ui-dev" / "README.md"

NODE = shutil.which("node")
pytestmark = pytest.mark.skipif(NODE is None, reason="Node is not installed")
needs_sh = pytest.mark.skipif(
    sys.platform == "win32", reason="the fake binary of this test is a shell script"
)


def node(script: str, *args: str) -> str:
    """Run a module script that imports `lib.mjs`. Returns what it printed."""
    assert NODE is not None
    result = subprocess.run(
        [NODE, "--input-type=module", "-e", script, *args],
        cwd=ROOT,
        capture_output=True,
        text=True,
        timeout=30,
        check=False,
    )
    assert result.returncode == 0, result.stderr
    return result.stdout.strip()


def test_the_record_tells_importlib_metadata_that_the_oracle_is_installed(
    tmp_path: Path,
) -> None:
    script = (
        'import { installOracleVersion } from "./tools/ui-dev/lib.mjs";'
        "console.log(installOracleVersion(process.argv[1], process.argv[2]));"
    )
    folder = tmp_path / "oracle-package"
    assert node(script, str(folder), "7.8.9") == str(folder)
    found = list(importlib.metadata.distributions(path=[str(folder)]))
    assert [(d.metadata["Name"], d.version) for d in found] == [
        ("ai-intervention-agent", "7.8.9")
    ]


def test_the_real_oracle_reports_the_number_of_the_record(tmp_path: Path) -> None:
    """Only where the oracle is set up (`AIIA_ORACLE_ROOT`, `AIIA_ORACLE_PYTHON`): CI has none."""
    root = os.environ.get("AIIA_ORACLE_ROOT")
    python = os.environ.get("AIIA_ORACLE_PYTHON")
    if (
        not root
        or not python
        or not (Path(root) / "src").is_dir()
        or not Path(python).exists()
    ):
        pytest.skip("no oracle: set AIIA_ORACLE_ROOT and AIIA_ORACLE_PYTHON")
    script = (
        'import { installOracleVersion } from "./tools/ui-dev/lib.mjs";'
        "console.log(installOracleVersion(process.argv[1], process.argv[2]));"
    )
    record = node(script, str(tmp_path / "oracle-package"), "7.8.9")

    def asks(*folders: str) -> str:
        result = subprocess.run(
            [
                python,
                "-c",
                "from ai_intervention_agent.web_ui import get_project_version;"
                "print(get_project_version())",
            ],
            cwd=root,
            env={
                **os.environ,
                "PYTHONPATH": os.pathsep.join(folders),
                "PYTHONDONTWRITEBYTECODE": "1",
            },
            capture_output=True,
            text=True,
            timeout=40,
            check=False,
        )
        assert result.returncode == 0, result.stderr
        return result.stdout.strip().splitlines()[-1]

    source = str(Path(root) / "src")
    assert asks(record, source) == "7.8.9"
    assert asks(source) != "7.8.9"


@needs_sh
def test_rust_version_is_the_last_word_of_the_version_line(tmp_path: Path) -> None:
    script = tmp_path / "fake-binary"
    script.write_text('#!/bin/sh\necho "ai-intervention-agent 3.4.5"\n', "utf-8")
    script.chmod(0o755)
    out = node(
        'import { rustVersion } from "./tools/ui-dev/lib.mjs";'
        "console.log(rustVersion(process.argv[1]));",
        str(script),
    )
    assert out == "3.4.5"


@needs_sh
def test_rust_version_is_null_for_a_missing_binary_and_for_an_answer_with_no_number(
    tmp_path: Path,
) -> None:
    odd = tmp_path / "odd-binary"
    odd.write_text('#!/bin/sh\necho "something else"\n', "utf-8")
    odd.chmod(0o755)
    out = node(
        'import { rustVersion } from "./tools/ui-dev/lib.mjs";'
        "console.log(JSON.stringify([rustVersion(process.argv[1]), rustVersion(process.argv[2])]));",
        str(tmp_path / "missing"),
        str(odd),
    )
    assert out == "[null,null]"


def test_start_oracle_puts_the_record_before_the_source_of_the_oracle() -> None:
    lib = LIB.read_text("utf-8")
    start = lib.index("export async function startOracle(")
    end = lib.index("\n}\n", start)
    body = lib[start:end]
    assert "const version = rustVersion();" in body
    assert "installOracleVersion(path.join(work, " in body
    assert re.search(
        r'PYTHONPATH: \[record, path\.join\(root, "src"\)\]\.filter\(Boolean\)\.join\(path\.delimiter\)',
        body,
    )


def test_the_readme_lists_both_helpers() -> None:
    text = README.read_text("utf-8")
    assert "`rustVersion(binary)`, `installOracleVersion(dir, version)`" in text
