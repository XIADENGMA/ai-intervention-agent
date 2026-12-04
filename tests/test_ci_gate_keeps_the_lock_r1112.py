"""The ``tools`` job of ``test.yml`` must leave ``uv.lock`` alone, and the committed lock must name only the public registry.

Many machines set a PyPI mirror as the default index in the user-level uv config. Under that
config ``uv lock --check`` calls the committed lock outdated, and every ``uv run`` without
``--frozen`` locks again: all registry entries and download URLs of ``uv.lock`` turn into
mirror URLs, and the ``size`` and ``upload-time`` fields disappear (a real run changed
about 3000 lines). The old CI gate ran ``uv run`` more than twenty times, and only its
``uv sync`` carried ``--frozen``. One gate run left that rewrite in the working tree, and a
later ``git add -u`` committed it.

The ``tools`` job now sets ``UV_FROZEN=1`` in its ``env``, which every ``uv`` child inherits.
A second test keeps a mirror rewrite out of the repository even when it gets past the first
guard. The file keeps its old name because the ``check-uv-lock-is-public`` hook names it.
"""

from __future__ import annotations

import re
from pathlib import Path
from typing import Any

import pytest
import yaml

REPO_ROOT = Path(__file__).resolve().parents[1]
TEST_YML = REPO_ROOT / ".github" / "workflows" / "test.yml"

PUBLIC_HOSTS = {"pypi.org", "files.pythonhosted.org"}
PUBLIC_REGISTRY = "https://pypi.org/simple"
# A package comes from the public registry, or it is this checkout. The checkout is a virtual
# project (``package = false`` in pyproject.toml), so uv writes ``virtual`` and not ``editable``.
ALLOWED_SOURCES = {f'{{ registry = "{PUBLIC_REGISTRY}" }}', '{ virtual = "." }'}
# The uv subcommands that lock the project again unless they get ``--frozen``.
LOCKING_SUBCOMMANDS = {"run", "sync", "export", "tree"}
# The tools job runs `uv sync` and about twenty `uv run` commands.
MIN_UV_COMMANDS = 15


def uv_commands(job: dict[str, Any]) -> list[list[str]]:
    """The locking ``uv`` commands of every ``run`` step of a job, as word lists."""
    found: list[list[str]] = []
    for step in job["steps"]:
        for line in str(step.get("run", "")).splitlines():
            for part in re.split(r"&&|[;|]", line):
                words = part.strip().split()
                if (
                    len(words) >= 2
                    and words[0] == "uv"
                    and words[1] in LOCKING_SUBCOMMANDS
                ):
                    found.append(words)
    return found


class TestTheToolsJobKeepsTheLock:
    def test_the_job_freezes_every_uv_command_through_its_env(self) -> None:
        job = yaml.safe_load(TEST_YML.read_text(encoding="utf-8"))["jobs"]["tools"]
        commands = uv_commands(job)

        assert len(commands) >= MIN_UV_COMMANDS, (
            f"the tools job runs only {len(commands)} uv commands; the test no longer covers it"
        )
        # The env reaches every uv command of the job, and the scripts that call uv.
        assert job["env"]["UV_FROZEN"] == "1"

    def test_no_other_job_runs_uv(self) -> None:
        # Another job that ran uv would need the same freeze. Today only the tools job uses it.
        jobs = yaml.safe_load(TEST_YML.read_text(encoding="utf-8"))["jobs"]
        others = {
            name: uv_commands(job) for name, job in jobs.items() if name != "tools"
        }

        assert {name: found for name, found in others.items() if found} == {}

    def test_the_finder_sees_a_plain_uv_run(self) -> None:
        job = {"steps": [{"run": "uv sync --frozen\nuv run pytest && echo ok"}]}

        assert uv_commands(job) == [
            ["uv", "sync", "--frozen"],
            ["uv", "run", "pytest"],
        ]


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

        assert len(sources) > 20, "uv.lock lists too few packages; the parse is wrong"
        odd = sorted(set(sources) - ALLOWED_SOURCES)
        assert not odd, f"packages with another source: {odd}"

    def test_the_lock_keeps_the_size_and_upload_time_of_its_files(self) -> None:
        # A mirror rewrite drops both fields; a good lock has them on nearly every file.
        files = re.findall(r"\{ url = \"[^\"]+\", hash = \"[^\"]+\"[^}]*\}", self.LOCK)
        complete = [
            entry for entry in files if "size = " in entry and "upload-time = " in entry
        ]

        assert len(files) > 300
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
    (source,) = re.findall(r"^source = (\{.*\})$", line, flags=re.MULTILINE)

    assert source not in ALLOWED_SOURCES
