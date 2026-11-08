"""R1049 — the package check of the dependency audit reads every JSON shape ``npm pack`` prints.

Why this exists
---------------
``scripts/dependency_audit.py`` accepts a dev-only npm finding (the ``brace-expansion`` family,
R711) only after ``npm pack --workspace ai-intervention-agent --dry-run --json`` has shown that no
``node_modules`` path would be packed.  ``_packaged_paths`` read that JSON as a list of package
objects, which is what npm 11 (the npm of Node 24 on CI) prints.  npm 12 with ``--workspace``
prints an object keyed by the workspace name instead (``{"ai-intervention-agent": {...}}``), and
the function raised ``returned non-list JSON``.  Nothing met it because no finding is accepted
since R1047; the next accepted exception, checked on a machine with npm 12, would have stopped the
audit with that error instead of a verdict.

The reverse mistake is as bad: an answer that lists no file at all (an object whose values have no
``files``, an empty list) used to give an empty path list, and an empty list passes the check.  It
proves nothing, so it is an error now.

What these tests pin
--------------------
* the list (npm 11), the object keyed by workspace (npm 12) and a lone package object all give
  the same paths, and a ``node_modules`` path is caught whichever of them carries it;
* entries that are not package objects are skipped, a root that is not a list or an object is an
  error, and so is an answer without a single file.

Method: ``_load_json_stdout`` is replaced by the JSON each npm version prints, so nothing here
runs npm.  The real output of npm 11.19.1 (a list) and npm 12.2.2 (an object keyed by workspace)
was checked by hand against the same function.
"""

from __future__ import annotations

from collections.abc import Callable
from typing import Any
from unittest import mock

import pytest

import scripts.dependency_audit as dependency_audit

WORKSPACE = "ai-intervention-agent"
CLEAN_FILES = ["package.json", "out/extension.js", "webview-ui.js"]
DIRTY_FILES = [*CLEAN_FILES, "node_modules/mocha/index.js"]


def package(paths: list[str]) -> dict[str, Any]:
    return {
        "id": f"{WORKSPACE}@1.9.1",
        "name": WORKSPACE,
        "files": [{"path": path, "size": 10, "mode": 420} for path in paths],
        "entryCount": len(paths),
    }


SHAPES: dict[str, Callable[[list[str]], Any]] = {
    "npm 11 list": lambda paths: [package(paths)],
    "npm 12 object keyed by workspace": lambda paths: {WORKSPACE: package(paths)},
    "a lone package object": package,
}


def paths_from(data: Any) -> list[str]:
    with mock.patch.object(dependency_audit, "_load_json_stdout", return_value=data):
        return dependency_audit._packaged_paths()


@pytest.mark.parametrize("shape", sorted(SHAPES))
def test_every_shape_gives_the_file_paths(shape: str) -> None:
    assert paths_from(SHAPES[shape](CLEAN_FILES)) == CLEAN_FILES


@pytest.mark.parametrize("shape", sorted(SHAPES))
def test_every_shape_catches_a_dev_dependency_in_the_package(shape: str) -> None:
    with (
        mock.patch.object(
            dependency_audit,
            "_load_json_stdout",
            return_value=SHAPES[shape](DIRTY_FILES),
        ),
        pytest.raises(RuntimeError, match="no longer dev-only"),
    ):
        dependency_audit._assert_accepted_npm_not_packaged()


def test_the_command_is_the_workspace_dry_run_in_json() -> None:
    with mock.patch.object(
        dependency_audit, "_load_json_stdout", return_value=[package(CLEAN_FILES)]
    ) as load:
        dependency_audit._packaged_paths()

    assert load.call_args.args[0] == [
        "npm",
        "pack",
        "--workspace",
        WORKSPACE,
        "--dry-run",
        "--json",
    ]


def test_entries_that_are_not_package_objects_are_skipped() -> None:
    listed = [
        "text",
        3,
        None,
        {"files": "not a list"},
        {"files": 5},
        package(CLEAN_FILES),
    ]
    assert paths_from(listed) == CLEAN_FILES

    keyed = {"warning": "text", "other": None, WORKSPACE: package(CLEAN_FILES)}
    assert paths_from(keyed) == CLEAN_FILES


def test_file_entries_without_a_path_are_skipped() -> None:
    data = [
        {
            "files": [
                {"size": 1},
                "package.json",
                {"path": 7},
                {"path": "out/extension.js"},
            ]
        }
    ]
    assert paths_from(data) == ["out/extension.js"]


@pytest.mark.parametrize("root", ["text", 3, None])
def test_a_root_that_is_neither_a_list_nor_an_object_is_an_error(root: Any) -> None:
    with pytest.raises(RuntimeError, match="neither a list nor an object"):
        paths_from(root)


@pytest.mark.parametrize(
    "data",
    [
        [],
        {},
        {WORKSPACE: {"files": []}},
        [{"name": WORKSPACE}],
    ],
    ids=[
        "empty list",
        "empty object",
        "workspace with an empty file list",
        "list entry without files",
    ],
)
def test_an_answer_without_a_single_file_is_an_error_not_a_pass(data: Any) -> None:
    with pytest.raises(RuntimeError, match="no files"):
        paths_from(data)
