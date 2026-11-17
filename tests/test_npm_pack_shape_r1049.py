"""``dependency_audit`` must parse every JSON shape ``npm pack --json`` prints.

npm 11 returns a list of package objects; npm 12 with ``--workspace`` returns an object keyed by
workspace name. Both must yield the same path list; ``node_modules`` in a packed path must fail.
An empty file list must be an error, not a silent pass.

Tests mock ``_load_json_stdout`` with recorded npm 11 and 12 output.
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
