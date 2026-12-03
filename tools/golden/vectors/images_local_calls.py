"""Record the calls that the tests of the local images make, for a Rust replay.

The local images slice recorded `local_images.py` over generated prompts and trees. This recorder
adds the calls that the tests themselves make, so that each case of a test file has a lock that
names it and that holds the Rust code to the whole answer of Python, not to the assertions of the
test. It runs the test files under the plugin `images_trace.py`, which wraps the functions of the
module, and keeps what each test passed in and what it got back, with the files under its folder.

The files are `TEST_FILES`. A case is a test of the file, with its parameters:

- `id`: the name of the test, with the parameters in brackets.
- `seam`: true when the test patches the module or the system under the call. Its answer depends
  on the patch, so no replay can reproduce it, and the Rust test names the test that holds the
  same rule. Its calls are not kept.
- `calls`: what the test asked, in order. A call has `fn`, `args`, `tree` (an index into `trees`),
  and `out`, or `skip` (the reason that `_read_image` refused a file) or `error`.
- `trees`: the files under the folder of the test, as `_local_images_tree.py` writes a tree.

A path below the folder of the test is `<root>`, and below the temporary folder, the working
directory and the home of the run `<temp>`, `<cwd>` and `<home>`. `<slashtmp>` is the real path of
`/tmp`. A text of more than 4096 characters is kept as `{"runs": [[piece, count], ...]}`, and an
answer of that size as its length and SHA-256.

Every case runs twice, under roots of different lengths, and the recorder stops if the two records
differ, because the Rust replay runs under a root of its own.
"""

from __future__ import annotations

import json
import os
import subprocess
import sys
import tempfile
from pathlib import Path
from typing import Any

sys.path.insert(0, str(Path(__file__).parent))

from _util import REPO, write_vectors

HERE = Path(__file__).parent

TEST_FILES = ("test_local_images_r726.py",)

# The length of the folder that the second run adds under the root of each test.
PAD = 40


def trace(test_file: str, pad: int) -> list[dict[str, Any]]:
    """Run one test file under the plugin and return its record."""
    with tempfile.TemporaryDirectory(prefix="images-trace-") as folder:
        out = Path(folder) / "trace.json"
        env = {
            **os.environ,
            "PYTHONPATH": os.pathsep.join([str(REPO / "src"), str(HERE)]),
            "AIIA_IMAGES_TRACE": str(out),
            "AIIA_IMAGES_PAD": str(pad),
        }
        done = subprocess.run(
            [
                sys.executable,
                "-m",
                "pytest",
                f"tests/{test_file}",
                "-p",
                "images_trace",
                "-p",
                "no:cacheprovider",
                "-q",
            ],
            cwd=REPO,
            env=env,
            check=False,
            capture_output=True,
            text=True,
        )
        if done.returncode != 0:
            raise SystemExit(
                f"{test_file} failed under the plugin:\n{done.stdout[-3000:]}"
            )
        return json.loads(out.read_text(encoding="utf-8"))


def record(test_file: str) -> list[dict[str, Any]]:
    first = trace(test_file, 0)
    second = trace(test_file, PAD)
    if first != second:
        differing = [a["id"] for a, b in zip(first, second, strict=True) if a != b]
        raise SystemExit(f"{test_file}: the length of the root changes {differing}")
    cases = []
    for case in first:
        if case["outcome"] != "passed":
            raise SystemExit(f"{test_file}: {case['id']} is {case['outcome']}")
        if case["seam"]:
            case = {"id": case["id"], "seam": True}
        else:
            case = {key: case[key] for key in ("id", "seam", "calls", "trees")}
        cases.append(case)
    return cases


def main() -> None:
    files = {name: record(name) for name in TEST_FILES}
    data = {
        "recorded_by": "tools/golden/vectors/images_local_calls.py",
        "files": files,
    }
    path = write_vectors("images_local_calls", data)
    for name, cases in files.items():
        calls = sum(len(case.get("calls", [])) for case in cases)
        seams = sum(case["seam"] for case in cases)
        print(
            f"{name}: {len(cases)} cases, {seams} seams, {calls} calls", file=sys.stderr
        )
    print(f"wrote {path}", file=sys.stderr)


if __name__ == "__main__":
    main()
