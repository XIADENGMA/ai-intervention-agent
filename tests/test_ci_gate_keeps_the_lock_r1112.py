"""``ci_gate --ci`` must leave ``uv.lock`` alone, and the committed lock must name only the public registry.

Many machines set a PyPI mirror as the default index in the user-level uv config. Under that
config ``uv lock --check`` calls the committed lock outdated, and every ``uv run`` without
``--frozen`` locks again: all registry entries and download URLs of ``uv.lock`` turn into
mirror URLs, and the ``size`` and ``upload-time`` fields disappear (a real run changed
about 3000 lines). The CI gate runs ``uv run`` more than twenty times, and only its
``uv sync`` carried ``--frozen``. One gate run left that rewrite in the working tree, and a
later ``git add -u`` committed it.

The gate now exports ``UV_FROZEN=1`` in ``--ci`` mode, which every ``uv`` child inherits.
Local runs without ``--ci`` stay as they were, because a developer who changes a dependency
needs ``uv run`` to lock again. A second test keeps a mirror rewrite out of the repository
even when it gets past the first guard.
"""

from __future__ import annotations

import os
import re
import sys
from pathlib import Path
from unittest import mock

import pytest

REPO_ROOT = Path(__file__).resolve().parents[1]
if str(REPO_ROOT) not in sys.path:
    sys.path.insert(0, str(REPO_ROOT))

from scripts import ci_gate

PUBLIC_HOSTS = {"pypi.org", "files.pythonhosted.org"}
PUBLIC_REGISTRY = "https://pypi.org/simple"
# The gate runs `uv sync` and about twenty `uv run` commands.
MIN_UV_COMMANDS = 15


def _run_the_gate(argv: list[str]) -> list[tuple[list[str], str | None, dict | None]]:
    """Run the real gate function with every command replaced by a recorder.

    Returns one ``(command, UV_FROZEN as the child would see it, explicit env)`` per command.
    The process environment is restored afterwards.
    """
    seen: list[tuple[list[str], str | None, dict | None]] = []

    def record(
        cmd: list[str], *, label: str | None = None, env: dict | None = None
    ) -> None:
        seen.append(
            (list(cmd), (env if env is not None else os.environ).get("UV_FROZEN"), env)
        )

    def record_warn(cmd: list[str], *, label: str) -> None:
        seen.append((list(cmd), os.environ.get("UV_FROZEN"), None))

    with (
        mock.patch.dict(os.environ, {"AIIA_SKIP_NODE_REDTEAM": "1"}),
        mock.patch.object(ci_gate, "_run", record),
        mock.patch.object(ci_gate, "_run_warn", record_warn),
        mock.patch.object(ci_gate, "_resolve_node_redteam_cmd", return_value=[]),
    ):
        os.environ.pop("UV_FROZEN", None)
        assert ci_gate._main_impl(argv) == 0
    return seen


class TestTheGateKeepsTheLock:
    def test_every_uv_command_of_the_ci_gate_inherits_the_freeze(self) -> None:
        seen = _run_the_gate(["--ci"])
        uv_commands = [item for item in seen if item[0][0] == "uv"]

        assert len(uv_commands) >= MIN_UV_COMMANDS, (
            f"the gate ran only {len(uv_commands)} uv commands; the test no longer covers the gate"
        )
        thawed = [" ".join(cmd) for cmd, frozen, _ in uv_commands if frozen != "1"]
        assert not thawed, f"these uv commands would lock again: {thawed}"

    def test_the_pytest_command_with_coverage_keeps_the_freeze(self) -> None:
        # With --with-coverage the gate hands pytest an explicit copy of the environment.
        seen = _run_the_gate(["--ci", "--with-coverage"])
        pytest_runs = [item for item in seen if item[0][:3] == ["uv", "run", "pytest"]]

        assert len(pytest_runs) == 1
        assert pytest_runs[0][2] is not None, "the coverage run must carry its own env"
        assert pytest_runs[0][2].get("UV_FROZEN") == "1"

    def test_a_local_run_does_not_force_the_freeze(self) -> None:
        seen = _run_the_gate([])
        uv_commands = [item for item in seen if item[0][0] == "uv"]

        assert len(uv_commands) >= MIN_UV_COMMANDS
        forced = [" ".join(cmd) for cmd, frozen, _ in uv_commands if frozen is not None]
        assert not forced, f"a local run must stay free to lock again: {forced}"

    def test_the_ci_gate_does_not_leak_the_freeze_into_the_next_test(self) -> None:
        before = os.environ.get("UV_FROZEN")
        _run_the_gate(["--ci"])
        assert os.environ.get("UV_FROZEN") == before


class TestTheCommittedLockIsPublic:
    LOCK = (REPO_ROOT / "uv.lock").read_text(encoding="utf-8")

    def test_every_download_url_names_a_public_host(self) -> None:
        hosts = set(re.findall(r"https?://([^/\"]+)", self.LOCK))

        assert hosts, "uv.lock names no URL at all; the parse is wrong"
        assert hosts <= PUBLIC_HOSTS, (
            f"uv.lock names a host that is not public: {sorted(hosts - PUBLIC_HOSTS)}. "
            "A mirror rewrote the lock; restore it with `git checkout <last good commit> -- uv.lock`."
        )

    def test_every_package_comes_from_pypi_or_this_checkout(self) -> None:
        sources = re.findall(r"^source = (\{.*\})$", self.LOCK, flags=re.MULTILINE)

        assert len(sources) > 50, "uv.lock lists too few packages; the parse is wrong"
        allowed = {f'{{ registry = "{PUBLIC_REGISTRY}" }}', '{ editable = "." }'}
        odd = sorted(set(sources) - allowed)
        assert not odd, f"packages with another source: {odd}"

    def test_the_lock_keeps_the_size_and_upload_time_of_its_files(self) -> None:
        # A mirror rewrite drops both fields; a good lock has them on nearly every file.
        files = re.findall(r"\{ url = \"[^\"]+\", hash = \"[^\"]+\"[^}]*\}", self.LOCK)
        complete = [
            entry for entry in files if "size = " in entry and "upload-time = " in entry
        ]

        assert len(files) > 500
        assert len(complete) / len(files) > 0.95, (
            f"only {len(complete)} of {len(files)} files carry size and upload-time"
        )


@pytest.mark.parametrize(
    "line",
    [
        'source = { registry = "https://mirrors.aliyun.com/pypi/simple/" }',
        'source = { registry = "https://pypi.tuna.tsinghua.edu.cn/simple" }',
        'source = { registry = "https://pypi.org/simple/" }',
    ],
)
def test_the_source_check_rejects_a_mirror_line(line: str) -> None:
    """Guard the guard: the allowed set must not accept a mirror or a near miss."""
    allowed = {f'{{ registry = "{PUBLIC_REGISTRY}" }}', '{ editable = "." }'}
    (source,) = re.findall(r"^source = (\{.*\})$", line, flags=re.MULTILINE)

    assert source not in allowed
