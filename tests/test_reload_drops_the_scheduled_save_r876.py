"""``reload()`` / ``restore_config()`` 取消已调度的 debounce 保存。

``ConfigManager`` 用 3 s 定时器写盘；``update_section`` 的定时器曾不会在 ``_load_config``
里取消，导致外置编辑 wins 后仍把内存配置写回文件。现由 ``reload`` 本身取消任何来源的
待写定时器；``reload`` 之后新调的保存仍可执行。测试用手动触发回调，不真等 3 s。
"""

from __future__ import annotations

import json
import logging
import threading
import tomllib
from collections.abc import Callable, Iterator
from pathlib import Path

import pytest

from ai_intervention_agent.config_manager import ConfigManager

#: A delay nobody waits for: these timers are never left to run by themselves.
PARKED = 600.0

#: A hand-written file that has none of the keys the defaults add.
MINIMAL = '[notification]\nbark_url = "https://A"\n'

#: The same file after someone edited it by hand while a save was waiting.
HAND_EDITED = '# edited by hand\n[notification]\nbark_url = "https://B"\n'

PROCESS_SIDE = "https://process-side"


def _set(manager: ConfigManager) -> None:
    manager.set("notification.bark_url", PROCESS_SIDE)


def _update(manager: ConfigManager) -> None:
    manager.update({"notification.bark_url": PROCESS_SIDE})


def _update_section(manager: ConfigManager) -> None:
    manager.update_section("notification", {"bark_url": PROCESS_SIDE})


def _import_config(manager: ConfigManager) -> None:
    manager.import_config({"notification": {"bark_url": PROCESS_SIDE}})


#: Every way the manager has of scheduling a save; only the last one records no pending key.
SCHEDULERS: dict[str, Callable[[ConfigManager], None]] = {
    "set": _set,
    "update": _update,
    "import_config": _import_config,
    "update_section": _update_section,
}


def fire_if_still_scheduled(timer: threading.Timer) -> bool:
    """Do what the timer thread does when its time has come, unless the timer was cancelled."""
    if timer.finished.is_set():
        return False
    timer.cancel()  # the thread must not run the callback a second time
    timer.function(*timer.args, **timer.kwargs)
    return True


@pytest.fixture
def manager(tmp_path: Path) -> Iterator[ConfigManager]:
    path = tmp_path / "config.toml"
    path.write_text(MINIMAL, encoding="utf-8")
    manager = ConfigManager(str(path))
    manager.stop_file_watcher()
    manager._save_delay = PARKED
    try:
        yield manager
    finally:
        with manager._lock:
            if manager._save_timer is not None:
                manager._save_timer.cancel()
                manager._save_timer = None


class TestAReloadDropsTheSaveScheduledBeforeIt:
    @pytest.mark.parametrize("how", list(SCHEDULERS))
    def test_the_timer_is_cancelled(self, manager: ConfigManager, how: str) -> None:
        SCHEDULERS[how](manager)
        timer = manager._save_timer
        assert timer is not None
        assert not timer.finished.is_set(), "nothing has run or cancelled it yet"

        manager.reload()

        assert manager._save_timer is None
        assert timer.finished.is_set(), (
            "the timer that was waiting must not be left to fire"
        )

    @pytest.mark.parametrize("how", list(SCHEDULERS))
    def test_a_hand_edited_file_is_left_alone_when_its_time_comes(
        self, manager: ConfigManager, how: str
    ) -> None:
        SCHEDULERS[how](manager)
        timer = manager._save_timer
        assert timer is not None
        manager.config_file.write_text(HAND_EDITED, encoding="utf-8")

        manager.reload()
        fire_if_still_scheduled(timer)

        assert manager.config_file.read_text(encoding="utf-8") == HAND_EDITED
        assert manager.get("notification.bark_url") == "https://B", (
            "the external edit wins"
        )

    def test_dropping_a_save_that_has_no_pending_key_is_not_a_warning(
        self, manager: ConfigManager, caplog: pytest.LogCaptureFixture
    ) -> None:
        _update_section(manager)

        with caplog.at_level(logging.WARNING):
            manager.reload()

        assert [
            r.getMessage() for r in caplog.records if r.levelno >= logging.WARNING
        ] == []

    def test_a_reload_with_nothing_scheduled_changes_nothing(
        self, manager: ConfigManager
    ) -> None:
        assert manager._save_timer is None
        before = manager.config_file.read_text(encoding="utf-8")

        manager.reload()
        manager.reload()

        assert manager._save_timer is None
        assert manager.config_file.read_text(encoding="utf-8") == before

    def test_a_save_scheduled_after_the_reload_still_runs(
        self, manager: ConfigManager
    ) -> None:
        manager.update_section("feedback", {"frontend_countdown": 124})
        manager.reload()

        manager.update_section("feedback", {"frontend_countdown": 125})
        timer = manager._save_timer
        assert timer is not None
        assert not timer.finished.is_set()
        assert fire_if_still_scheduled(timer)

        saved = tomllib.loads(manager.config_file.read_text(encoding="utf-8"))
        assert saved["feedback"]["frontend_countdown"] == 125


class TestRestoreConfigDropsItToo:
    """``restore_config`` swaps the in-memory config for the restored file through ``_load_config``."""

    def test_the_save_scheduled_before_the_restore_does_not_rewrite_the_restored_file(
        self, manager: ConfigManager, tmp_path: Path
    ) -> None:
        backup = tmp_path / "backup.json"
        backup.write_text(
            json.dumps({"config": {"notification": {"bark_url": "https://R"}}}),
            encoding="utf-8",
        )
        _update_section(manager)
        timer = manager._save_timer
        assert timer is not None

        assert manager.restore_config(str(backup)) is True
        restored = manager.config_file.read_text(encoding="utf-8")
        assert tomllib.loads(restored) == {"notification": {"bark_url": "https://R"}}, (
            "the restored file must lack the default keys, or the stray save would have nothing to add"
        )
        fire_if_still_scheduled(timer)

        assert manager._save_timer is None
        assert manager.config_file.read_text(encoding="utf-8") == restored
