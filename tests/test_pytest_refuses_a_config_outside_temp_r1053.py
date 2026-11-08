"""R1053 — the test suite refuses to run against a config file outside a temporary directory.

Why this exists
---------------
``tests/conftest.py`` points ``AI_INTERVENTION_AGENT_CONFIG_FILE`` at a file in a temporary directory
of its own, so the tests never read or write the config of whoever runs them.  It leaves a value that
is already set alone (R798: "pointing the suite at a config file of your own keeps working"), and it
resets that file to the defaults only while it lies in its own directory.  So a shell that has the
variable exported for another reason (the MCP server of the same checkout is usually started that
way, with the real config) ran the whole suite against the real config: ``ConfigManager.reload()``
before every test, tests that save settings, rotate the API token or edit the notification section.
Nothing warns about it, and the damage is a config that quietly changed.  A scratch config of a
probe that was left exported in a persistent shell did exactly that to the scratch file.

What these tests pin
--------------------
* A value that is set and does not resolve to a place inside a temporary directory (the interpreter's
  ``tempfile.gettempdir()``, ``/tmp``, ``/var/tmp``) stops pytest at ``pytest_configure``, before
  anything is collected or any fixture ran: exit code 4 (usage error), the message names the
  variable and the path, and no test ran.
* The path is *resolved* first, so the checks cannot be fooled by the spelling: ``..`` out of the
  temporary directory, a symlink inside it that leads out, a sibling that only starts with the same
  characters (``/tmp-elsewhere``), a ``~`` and a directory called ``tmp`` somewhere else are all
  outside; a path that cannot be resolved at all is outside too.
* What worked stays working: nothing set, an empty value, a path inside a temporary directory (the
  explicit choice of R798) and the directory-style value with a trailing slash.

Pattern: C (runtime) — the real ``tests/conftest.py`` is loaded by fresh pytest processes
(``-p tests.conftest``, the way R1041 does it), with a throwaway ``HOME`` so that nothing of the
developer's is within reach even if a check were missing.
"""

from __future__ import annotations

import os
import subprocess
import sys
import tempfile
from pathlib import Path

import pytest

import tests.conftest as conftest_module

REPO_ROOT = Path(__file__).resolve().parent.parent
SRC_DIR = REPO_ROOT / "src"
ENV_NAME = conftest_module._CONFIG_ENV

posix_only = pytest.mark.skipif(os.name == "nt", reason="needs POSIX paths")

# A place that is outside every temporary directory and that nothing can be written to:
# ``/dev/null`` is a file, so no config can ever be created below it.
UNWRITABLE_ELSEWHERE = "/dev/null/aiia-r1053"


def _is_temporary(raw: str) -> bool:
    return bool(conftest_module._is_in_a_temporary_directory(raw))


# ------------------------------------------------------------------------------ the check itself
class TestWhatCountsAsTemporary:
    def test_the_interpreters_temporary_directory(self) -> None:
        inside = Path(tempfile.gettempdir()) / "r1053" / "config.toml"
        assert _is_temporary(str(inside))

    def test_the_directory_itself_and_a_directory_style_value(self) -> None:
        root = tempfile.gettempdir()
        assert _is_temporary(root)
        assert _is_temporary(root + os.sep + "r1053" + os.sep)

    @posix_only
    @pytest.mark.parametrize(
        "raw", ["/tmp/r1053/config.toml", "/var/tmp/r1053/config.toml"]
    )
    def test_the_conventional_directories(self, raw: str) -> None:
        assert _is_temporary(raw)

    def test_the_real_config_locations_are_not_temporary(self) -> None:
        home = Path.home()
        for place in (
            home / ".config" / "ai-intervention-agent" / "config.toml",
            home
            / "Library"
            / "Application Support"
            / "ai-intervention-agent"
            / "config.toml",
            REPO_ROOT / "config.toml",
        ):
            assert not _is_temporary(str(place)), place

    def test_a_directory_that_is_only_called_tmp_is_not_temporary(self) -> None:
        assert not _is_temporary(str(Path.home() / "tmp" / "config.toml"))
        assert not _is_temporary(str(REPO_ROOT / "tmp" / "config.toml"))

    def test_a_sibling_that_starts_with_the_same_characters_is_not_temporary(
        self,
    ) -> None:
        root = tempfile.gettempdir().rstrip(os.sep)
        assert not _is_temporary(root + "-elsewhere" + os.sep + "config.toml")

    def test_dotdot_out_of_the_temporary_directory_is_not_temporary(self) -> None:
        escaping = (
            Path(tempfile.gettempdir()) / ".." / "r1053-elsewhere" / "config.toml"
        )
        assert not _is_temporary(str(escaping))
        back_in = (
            Path(tempfile.gettempdir()) / ".." / Path(tempfile.gettempdir()).name / "x"
        )
        assert _is_temporary(str(back_in)), "a detour that comes back is still inside"

    def test_a_symlink_inside_the_temporary_directory_that_leads_out_is_not_temporary(
        self, tmp_path: Path
    ) -> None:
        link = tmp_path / "link"
        link.symlink_to(REPO_ROOT, target_is_directory=True)
        assert not _is_temporary(str(link / "config.toml"))

    def test_a_tilde_is_expanded(
        self, monkeypatch: pytest.MonkeyPatch, tmp_path: Path
    ) -> None:
        # From inside a temporary directory, so that a "~" taken as an ordinary name would count.
        monkeypatch.chdir(tmp_path)
        assert not _is_temporary("~/r1053/config.toml")

    def test_a_relative_path_is_judged_where_it_points(
        self, monkeypatch: pytest.MonkeyPatch, tmp_path: Path
    ) -> None:
        monkeypatch.chdir(REPO_ROOT)
        assert not _is_temporary("config.toml")
        monkeypatch.chdir(tmp_path)
        assert _is_temporary("config.toml") == _is_temporary(
            str(tmp_path / "config.toml")
        )

    def test_a_path_that_cannot_be_resolved_is_not_temporary(self) -> None:
        assert not _is_temporary(
            str(Path(tempfile.gettempdir()) / "r1053") + "\0/config.toml"
        )


# ------------------------------------------------------------------------------ real pytest processes
def _run_pytest(tmp_path: Path, config: str | None) -> subprocess.CompletedProcess[str]:
    """A fresh pytest process with the repo's conftest, one trivial test, and ``config`` exported."""
    test_file = tmp_path / "test_nothing_r1053.py"
    test_file.write_text("def test_nothing():\n    pass\n", encoding="utf-8")
    home = tmp_path / "home"
    home.mkdir(exist_ok=True)
    env = {k: v for k, v in os.environ.items() if not k.startswith("PYTEST_")}
    env.pop(ENV_NAME, None)
    env.update(
        HOME=str(home),
        XDG_CONFIG_HOME=str(home / ".config"),
        PYTHONPATH=str(SRC_DIR),
    )
    if config is not None:
        env[ENV_NAME] = config
    return subprocess.run(
        [
            sys.executable,
            "-m",
            "pytest",
            "-c",
            str(REPO_ROOT / "pytest.ini"),
            "--rootdir",
            str(REPO_ROOT),
            "-p",
            "no:cacheprovider",
            "-q",
            "-o",
            "log_cli=false",
            "-p",
            "tests.conftest",
            str(test_file),
        ],
        cwd=REPO_ROOT,
        env=env,
        capture_output=True,
        text=True,
        timeout=180,
        check=False,
    )


USAGE_ERROR = 4


@posix_only
class TestAnOutsidePathStopsPytestBeforeAnythingRuns:
    @pytest.mark.parametrize(
        "config",
        [
            UNWRITABLE_ELSEWHERE + "/config.toml",
            UNWRITABLE_ELSEWHERE + "/",
        ],
        ids=["a file", "a directory"],
    )
    def test_the_run_is_refused(self, tmp_path: Path, config: str) -> None:
        done = _run_pytest(tmp_path, config)
        assert done.returncode == USAGE_ERROR, f"{done.stdout}\n{done.stderr}"
        assert "ERROR" in done.stderr
        assert ENV_NAME in done.stderr
        assert config in done.stderr
        assert "临时目录" in done.stderr
        assert "passed" not in done.stdout and "1 passed" not in done.stderr

    def test_a_symlink_in_the_temporary_directory_does_not_get_it_through(
        self, tmp_path: Path
    ) -> None:
        link = tmp_path / "link"
        link.symlink_to("/dev/null")
        done = _run_pytest(tmp_path, str(link / "aiia-r1053" / "config.toml"))
        assert done.returncode == USAGE_ERROR, f"{done.stdout}\n{done.stderr}"
        assert ENV_NAME in done.stderr


class TestWhatWorkedKeepsWorking:
    def test_nothing_exported(self, tmp_path: Path) -> None:
        done = _run_pytest(tmp_path, None)
        assert done.returncode == 0, f"{done.stdout}\n{done.stderr}"
        assert "1 passed" in done.stdout

    def test_an_empty_value_is_not_a_path(self, tmp_path: Path) -> None:
        done = _run_pytest(tmp_path, "")
        assert done.returncode == 0, f"{done.stdout}\n{done.stderr}"
        assert "1 passed" in done.stdout

    @pytest.mark.parametrize("style", ["file", "directory"])
    def test_a_path_in_a_temporary_directory_is_the_explicit_choice_of_r798(
        self, tmp_path: Path, style: str
    ) -> None:
        chosen = str(tmp_path / "my-config" / "config.toml")
        if style == "directory":
            chosen = str(tmp_path / "my-config") + os.sep
        done = _run_pytest(tmp_path, chosen)
        assert done.returncode == 0, f"{done.stdout}\n{done.stderr}"
        assert "1 passed" in done.stdout
        assert "ERROR" not in done.stderr
