"""On Windows a whole-file write waits for a file that another process holds for a moment.

Antivirus, the search indexer and cloud sync open a file for a few milliseconds after it was
written. A handle without ``FILE_SHARE_DELETE`` makes ``os.replace`` fail with ``WinError`` 5, 32
or 33 during that time. The write retries a few times, within half a second, and gives up with the
original error after that. No other failure is retried, and no other platform retries at all.

There is no Windows runner here, so each test injects the error that Windows raises.
"""

from __future__ import annotations

import errno
import os
import types
from collections.abc import Callable
from pathlib import Path

import pytest

from ai_intervention_agent import config_utils
from ai_intervention_agent.config_utils import atomic_write_text


class WinError(PermissionError):
    """The error that ``os.replace`` raises on Windows for a file in use."""

    def __init__(self, winerror: int) -> None:
        super().__init__(errno.EACCES, "Access is denied")
        self.winerror = winerror


def names_in(directory: Path) -> list[str]:
    return sorted(entry.name for entry in directory.iterdir())


@pytest.fixture
def sleeps(monkeypatch: pytest.MonkeyPatch) -> list[float]:
    """Every wait of the write, without waiting. Other threads keep the real ``time``."""
    recorded: list[float] = []
    stand_in = types.SimpleNamespace(sleep=recorded.append)
    monkeypatch.setattr(config_utils, "time", stand_in)
    return recorded


@pytest.fixture
def on_windows(monkeypatch: pytest.MonkeyPatch) -> None:
    monkeypatch.setattr(config_utils, "_IS_WINDOWS", True)


@pytest.fixture
def fail_replace(
    monkeypatch: pytest.MonkeyPatch,
) -> Callable[[Path, list[BaseException]], list[str]]:
    """Make the next renames onto ``target`` raise ``errors`` in turn, then work as usual.

    Returns the list that gets one entry per rename onto ``target``. Renames onto any other file
    pass through, so a thread of another test is not affected.
    """
    real_replace = os.replace

    def install(target: Path, errors: list[BaseException]) -> list[str]:
        pending = list(errors)
        calls: list[str] = []

        def replace(source: str, destination: str) -> None:
            if os.fspath(destination) != os.fspath(target):
                real_replace(source, destination)
                return
            calls.append(os.fspath(destination))
            if pending:
                raise pending.pop(0)
            real_replace(source, destination)

        monkeypatch.setattr(os, "replace", replace)
        return calls

    return install


def test_a_busy_target_is_retried_until_it_is_free(
    tmp_path: Path,
    on_windows: None,
    sleeps: list[float],
    fail_replace: Callable[[Path, list[BaseException]], list[str]],
) -> None:
    target = tmp_path / "config.toml"
    target.write_text("old", encoding="utf-8")
    calls = fail_replace(target, [WinError(32), WinError(5), WinError(33)])

    atomic_write_text(target, "new")

    assert target.read_text(encoding="utf-8") == "new"
    assert names_in(tmp_path) == ["config.toml"]
    assert len(calls) == 4
    assert len(sleeps) == 3
    assert sleeps == sorted(sleeps)
    assert all(0 < wait <= 0.25 for wait in sleeps)


def test_a_target_that_stays_busy_fails_with_its_own_error_in_under_half_a_second(
    tmp_path: Path,
    on_windows: None,
    sleeps: list[float],
    fail_replace: Callable[[Path, list[BaseException]], list[str]],
) -> None:
    target = tmp_path / "config.toml"
    target.write_text("old", encoding="utf-8")
    calls = fail_replace(target, [WinError(32) for _ in range(50)])

    with pytest.raises(PermissionError) as raised:
        atomic_write_text(target, "new")

    assert getattr(raised.value, "winerror", None) == 32
    assert len(sleeps) >= 2
    assert sum(sleeps) < 0.5
    assert len(calls) == len(sleeps) + 1
    assert target.read_text(encoding="utf-8") == "old"
    assert names_in(tmp_path) == ["config.toml"]


@pytest.mark.parametrize(
    "error",
    [
        pytest.param(WinError(1314), id="a privilege the process does not hold"),
        pytest.param(PermissionError(errno.EACCES, "denied"), id="no Windows code"),
        pytest.param(OSError(errno.ENOSPC, "disk full"), id="disk full"),
    ],
)
def test_any_other_failure_is_raised_at_once(
    tmp_path: Path,
    on_windows: None,
    sleeps: list[float],
    fail_replace: Callable[[Path, list[BaseException]], list[str]],
    error: OSError,
) -> None:
    target = tmp_path / "config.toml"
    target.write_text("old", encoding="utf-8")
    calls = fail_replace(target, [error])

    with pytest.raises(type(error)):
        atomic_write_text(target, "new")

    assert len(calls) == 1
    assert sleeps == []
    assert target.read_text(encoding="utf-8") == "old"
    assert names_in(tmp_path) == ["config.toml"]


def test_a_platform_other_than_windows_never_waits(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    sleeps: list[float],
    fail_replace: Callable[[Path, list[BaseException]], list[str]],
) -> None:
    monkeypatch.setattr(config_utils, "_IS_WINDOWS", False)
    target = tmp_path / "config.toml"
    target.write_text("old", encoding="utf-8")
    calls = fail_replace(target, [WinError(32)])

    with pytest.raises(PermissionError):
        atomic_write_text(target, "new")

    assert len(calls) == 1
    assert sleeps == []
    assert target.read_text(encoding="utf-8") == "old"
    assert names_in(tmp_path) == ["config.toml"]


def test_an_interrupt_during_the_wait_leaves_no_temporary_file(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    on_windows: None,
    fail_replace: Callable[[Path, list[BaseException]], list[str]],
) -> None:
    def interrupted(seconds: float) -> None:
        raise KeyboardInterrupt

    monkeypatch.setattr(config_utils, "time", types.SimpleNamespace(sleep=interrupted))
    target = tmp_path / "config.toml"
    target.write_text("old", encoding="utf-8")
    fail_replace(target, [WinError(32)])

    with pytest.raises(KeyboardInterrupt):
        atomic_write_text(target, "new")

    assert target.read_text(encoding="utf-8") == "old"
    assert names_in(tmp_path) == ["config.toml"]
