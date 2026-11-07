"""R1003: a save does not put this process's copy over a newer edit of the file.

``ConfigManager`` keeps the config in memory and writes it behind a 3 s debounce; the file watcher
looks at the file's mtime every 2 s and reloads it when it changed, and the policy is that the
external edit wins (R876): whatever this process had not saved yet is dropped.  The save itself,
though, serialised the in-memory config onto the text this process had last read or written
(``_original_content``) without looking at the file, so the policy held only when the watcher
looked first.  A hand edit made in the two seconds before a settings change from the page was
written, or a setting saved by another process on the same file, came back overwritten with this
process's stale copy, comments included; a process that exited with an old copy did the same to a
change saved a moment before.  ``_save_network_security_config_immediate`` (API token rotation,
the access-control settings) did it every time: it read the file but patched the section into
``_original_content``, so a hand edit to any other section that the watcher had not loaded yet was
reverted, and a file that was empty when it was loaded and filled in by hand afterwards was
written back empty.

Both now compare the file with ``_original_content`` first.  The debounced save (and
``force_save``) writes nothing when the file changed and reloads it instead: the edit wins, as when
the watcher looks first, and ``_last_file_mtime`` is left alone so the watcher still sees the
change and tells the other components.  The network_security save reloads and then patches the
section into what it read, inside the lock, so the section the caller is waiting for is written and
the other edit is kept; a file that no longer parses is refused as at load time (R783).  The
comparison is by content: a touched file (new mtime, same text), a BOM, CRLF line endings and a
deleted file are not edits.  Nothing here waits for a timer: the delay is parked far away and "the
time has come" is done by hand, as the timer thread would.
"""

from __future__ import annotations

import json
import logging
import os
import shutil
import threading
import tomllib
from collections.abc import Callable, Iterator
from pathlib import Path

import pytest

from ai_intervention_agent.config_manager import ConfigManager

REPO_ROOT = Path(__file__).resolve().parent.parent
TEMPLATE = REPO_ROOT / "config.toml.default"

#: A delay nobody waits for: these timers are never left to run by themselves.
PARKED = 600.0

MINIMAL = '[notification]\nbark_url = "https://A"\n'
HAND_EDITED = '# edited by hand\n[notification]\nbark_url = "https://B"\n'
PROCESS_SIDE = "https://process-side"

NS_CHANGE = {"trusted_proxy_hops": 1}


def _set(manager: ConfigManager) -> None:
    manager.set("notification.bark_url", PROCESS_SIDE)


def _update(manager: ConfigManager) -> None:
    manager.update({"notification.bark_url": PROCESS_SIDE})


def _update_section(manager: ConfigManager) -> None:
    manager.update_section("notification", {"bark_url": PROCESS_SIDE})


def _import_config(manager: ConfigManager) -> None:
    manager.import_config({"notification": {"bark_url": PROCESS_SIDE}})


SCHEDULERS: dict[str, Callable[[ConfigManager], None]] = {
    "set": _set,
    "update": _update,
    "import_config": _import_config,
    "update_section": _update_section,
}


def time_comes(manager: ConfigManager) -> None:
    """Do what the timer thread does when its time has come."""
    timer = manager._save_timer
    assert timer is not None, "a save must be scheduled"
    assert not timer.finished.is_set()
    timer.cancel()
    timer.function(*timer.args, **timer.kwargs)


def edit_by_hand(path: Path, text: str) -> None:
    """Write the file as another program would, with an mtime the watcher has not seen."""
    path.write_text(text, encoding="utf-8")
    newer = path.stat().st_mtime_ns + 5_000_000_000
    os.utime(path, ns=(newer, newer))


def open_manager(path: Path) -> ConfigManager:
    manager = ConfigManager(str(path))
    manager.stop_file_watcher()
    manager._save_delay = PARKED
    return manager


def close_manager(manager: ConfigManager) -> None:
    with manager._lock:
        if manager._save_timer is not None:
            manager._save_timer.cancel()
            manager._save_timer = None


@pytest.fixture
def make_manager(tmp_path: Path) -> Iterator[Callable[..., ConfigManager]]:
    opened: list[ConfigManager] = []

    def make(text: str | bytes = MINIMAL, name: str = "config.toml") -> ConfigManager:
        path = tmp_path / name
        if not path.exists():
            if isinstance(text, bytes):
                path.write_bytes(text)
            else:
                path.write_text(text, encoding="utf-8", newline="")
        manager = open_manager(path)
        opened.append(manager)
        return manager

    yield make
    for manager in opened:
        close_manager(manager)


def bark_url_on_disk(path: Path) -> str:
    return tomllib.loads(path.read_text(encoding="utf-8"))["notification"]["bark_url"]


class TestTheDebouncedSaveLeavesANewerEditAlone:
    @pytest.mark.parametrize("how", list(SCHEDULERS))
    def test_the_edit_is_kept_when_the_timer_comes_before_the_watcher(
        self, make_manager: Callable[..., ConfigManager], how: str
    ) -> None:
        manager = make_manager()
        SCHEDULERS[how](manager)
        edit_by_hand(manager.config_file, HAND_EDITED)

        time_comes(manager)

        assert manager.config_file.read_text(encoding="utf-8") == HAND_EDITED
        assert manager.get("notification.bark_url") == "https://B", (
            "the process now has the edit, as when the watcher looks first"
        )

    def test_the_dropped_change_is_a_warning_that_names_the_file(
        self,
        make_manager: Callable[..., ConfigManager],
        caplog: pytest.LogCaptureFixture,
    ) -> None:
        manager = make_manager()
        _update_section(manager)
        edit_by_hand(manager.config_file, HAND_EDITED)

        with caplog.at_level(logging.WARNING):
            time_comes(manager)

        warnings = [
            r.getMessage() for r in caplog.records if r.levelno >= logging.WARNING
        ]
        assert len(warnings) == 1, warnings
        assert str(manager.config_file) in warnings[0]

    def test_the_watcher_still_sees_the_edit(
        self, make_manager: Callable[..., ConfigManager]
    ) -> None:
        manager = make_manager()
        _update_section(manager)
        edit_by_hand(manager.config_file, HAND_EDITED)

        time_comes(manager)

        assert manager.config_file.stat().st_mtime > manager._last_file_mtime, (
            "the watcher must reload and tell the other components about the edit"
        )

    def test_the_next_save_is_written_on_top_of_the_edit(
        self, make_manager: Callable[..., ConfigManager]
    ) -> None:
        manager = make_manager()
        _update_section(manager)
        edit_by_hand(manager.config_file, HAND_EDITED)
        time_comes(manager)

        manager.update_section("notification", {"bark_url": "https://C"})
        time_comes(manager)

        written = manager.config_file.read_text(encoding="utf-8")
        assert bark_url_on_disk(manager.config_file) == "https://C"
        assert written.startswith("# edited by hand\n"), written

    def test_without_an_edit_the_save_is_written(
        self, make_manager: Callable[..., ConfigManager]
    ) -> None:
        manager = make_manager()
        _update_section(manager)

        time_comes(manager)

        assert bark_url_on_disk(manager.config_file) == PROCESS_SIDE


class TestWhatIsNotAnEdit:
    def test_a_touched_file(self, make_manager: Callable[..., ConfigManager]) -> None:
        manager = make_manager()
        _update_section(manager)
        edit_by_hand(manager.config_file, MINIMAL)

        time_comes(manager)

        assert bark_url_on_disk(manager.config_file) == PROCESS_SIDE

    def test_a_file_with_a_bom(
        self, make_manager: Callable[..., ConfigManager]
    ) -> None:
        manager = make_manager(b"\xef\xbb\xbf" + MINIMAL.encode("utf-8"))
        _update_section(manager)

        time_comes(manager)

        assert bark_url_on_disk(manager.config_file) == PROCESS_SIDE

    def test_crlf_line_endings(
        self, make_manager: Callable[..., ConfigManager]
    ) -> None:
        manager = make_manager(MINIMAL.replace("\n", "\r\n"))
        assert b"\r\n" in manager.config_file.read_bytes()
        _update_section(manager)

        time_comes(manager)

        assert bark_url_on_disk(manager.config_file) == PROCESS_SIDE

    def test_a_deleted_file_is_written_again(
        self, make_manager: Callable[..., ConfigManager]
    ) -> None:
        manager = make_manager()
        _update_section(manager)
        manager.config_file.unlink()

        time_comes(manager)

        assert bark_url_on_disk(manager.config_file) == PROCESS_SIDE

    def test_a_file_that_cannot_be_read_is_written_as_before(
        self,
        make_manager: Callable[..., ConfigManager],
        monkeypatch: pytest.MonkeyPatch,
    ) -> None:
        manager = make_manager()
        _update_section(manager)
        target = manager.config_file
        real_read_text = Path.read_text

        def refuse(
            self: Path, encoding: str | None = None, errors: str | None = None
        ) -> str:
            if self == target:
                raise PermissionError(13, "Permission denied", str(self))
            return real_read_text(self, encoding=encoding, errors=errors)

        with monkeypatch.context() as patched:
            patched.setattr(Path, "read_text", refuse)
            time_comes(manager)

        assert bark_url_on_disk(target) == PROCESS_SIDE

    def test_bytes_that_are_not_utf8_are_an_edit(
        self, make_manager: Callable[..., ConfigManager]
    ) -> None:
        manager = make_manager()
        _update_section(manager)
        garbage = b'[notification]\nbark_url = "\xff\xfe"\n'
        manager.config_file.write_bytes(garbage)

        time_comes(manager)

        assert manager.config_file.read_bytes() == garbage


class TestForceSaveAndExit:
    def test_force_save_keeps_a_newer_edit(
        self, make_manager: Callable[..., ConfigManager]
    ) -> None:
        manager = make_manager()
        _update_section(manager)
        edit_by_hand(manager.config_file, HAND_EDITED)

        manager.force_save()

        assert manager.config_file.read_text(encoding="utf-8") == HAND_EDITED

    def test_a_process_exiting_with_an_old_copy_keeps_what_another_one_saved(
        self, make_manager: Callable[..., ConfigManager]
    ) -> None:
        first = make_manager()
        second = open_manager(first.config_file)
        try:
            first.update_section("notification", {"bark_url": "https://first"})
            first.force_save()
            # 没有改动的进程退出时不保存（R1005），这里要的是带着旧副本、又有修改要写的退出
            second.update_section("feedback", {"frontend_countdown": 123})

            second.shutdown()

            assert bark_url_on_disk(first.config_file) == "https://first"
            assert second.get("notification.bark_url") == "https://first"
        finally:
            close_manager(second)

    def test_of_two_processes_the_one_that_saved_first_keeps_its_change(
        self, make_manager: Callable[..., ConfigManager]
    ) -> None:
        first = make_manager()
        second = open_manager(first.config_file)
        try:
            first.update_section("notification", {"bark_url": "https://first"})
            second.update_section("notification", {"bark_url": "https://second"})

            time_comes(first)
            time_comes(second)

            assert bark_url_on_disk(first.config_file) == "https://first"
            assert second.get("notification.bark_url") == "https://first"
        finally:
            close_manager(second)


class TestTheNetworkSecuritySave:
    @pytest.fixture
    def from_template(self, tmp_path: Path) -> Iterator[ConfigManager]:
        path = tmp_path / "config.toml"
        shutil.copyfile(TEMPLATE, path)
        manager = open_manager(path)
        try:
            yield manager
        finally:
            close_manager(manager)

    @staticmethod
    def hand_edit_volume(manager: ConfigManager) -> None:
        text = manager.config_file.read_text(encoding="utf-8")
        assert "sound_volume = 80" in text
        edit_by_hand(
            manager.config_file, text.replace("sound_volume = 80", "sound_volume = 33")
        )

    def test_a_hand_edit_to_another_section_is_kept(
        self, from_template: ConfigManager
    ) -> None:
        self.hand_edit_volume(from_template)

        from_template.update_network_security_config(NS_CHANGE)

        saved = tomllib.loads(from_template.config_file.read_text(encoding="utf-8"))
        assert saved["notification"]["sound_volume"] == 33
        assert saved["network_security"]["trusted_proxy_hops"] == 1
        assert from_template.get_section("notification")["sound_volume"] == 33

    def test_a_later_save_of_another_section_keeps_it_too(
        self, from_template: ConfigManager
    ) -> None:
        self.hand_edit_volume(from_template)
        from_template.update_network_security_config(NS_CHANGE)

        from_template.update_section("feedback", {"frontend_countdown": 123})
        from_template.force_save()

        saved = tomllib.loads(from_template.config_file.read_text(encoding="utf-8"))
        assert saved["notification"]["sound_volume"] == 33
        assert saved["feedback"]["frontend_countdown"] == 123
        assert saved["network_security"]["trusted_proxy_hops"] == 1

    def test_comments_of_the_edited_file_are_kept(
        self, from_template: ConfigManager
    ) -> None:
        text = from_template.config_file.read_text(encoding="utf-8")
        edit_by_hand(from_template.config_file, "# my own note\n" + text)

        from_template.update_network_security_config(NS_CHANGE)

        assert from_template.config_file.read_text(encoding="utf-8").startswith(
            "# my own note\n"
        )

    def test_without_an_edit_nothing_is_reloaded(
        self, from_template: ConfigManager, monkeypatch: pytest.MonkeyPatch
    ) -> None:
        reloads: list[None] = []
        monkeypatch.setattr(from_template, "reload", lambda: reloads.append(None))

        from_template.update_network_security_config(NS_CHANGE)
        from_template.update_network_security_config({"trusted_proxy_hops": 2})

        assert reloads == []
        saved = tomllib.loads(from_template.config_file.read_text(encoding="utf-8"))
        assert saved["network_security"]["trusted_proxy_hops"] == 2

    def test_a_file_that_no_longer_parses_is_refused_and_kept(
        self, from_template: ConfigManager
    ) -> None:
        broken = "[notification\nsound_volume = 33\n"
        edit_by_hand(from_template.config_file, broken)

        with pytest.raises(RuntimeError):
            from_template.update_network_security_config(NS_CHANGE)

        assert from_template.config_file.read_text(encoding="utf-8") == broken

    def test_an_empty_file_filled_in_by_hand_is_not_written_back_empty(
        self, make_manager: Callable[..., ConfigManager]
    ) -> None:
        manager = make_manager("")
        edit_by_hand(manager.config_file, HAND_EDITED)

        manager.update_network_security_config(NS_CHANGE)

        saved_text = manager.config_file.read_text(encoding="utf-8")
        saved = tomllib.loads(saved_text)
        assert saved["notification"]["bark_url"] == "https://B"
        assert saved["network_security"]["trusted_proxy_hops"] == 1
        assert saved_text.startswith("# edited by hand\n")

    def test_a_json_file_keeps_the_edit(
        self, make_manager: Callable[..., ConfigManager]
    ) -> None:
        manager = make_manager(
            '{"notification": {"bark_url": "https://A"}}', name="config.json"
        )
        edit_by_hand(manager.config_file, '{"notification": {"bark_url": "https://B"}}')

        manager.update_network_security_config(NS_CHANGE)

        saved = json.loads(manager.config_file.read_text(encoding="utf-8"))
        assert saved["notification"]["bark_url"] == "https://B"
        assert saved["network_security"]["trusted_proxy_hops"] == 1
        assert manager.get("notification.bark_url") == "https://B"

    def test_the_file_is_read_and_written_inside_the_lock(
        self, from_template: ConfigManager, monkeypatch: pytest.MonkeyPatch
    ) -> None:
        lock = from_template._lock

        def another_thread_can_take_the_lock() -> bool:
            taken: list[bool] = []

            def try_it() -> None:
                got = lock.acquire(blocking=False)
                if got:
                    lock.release()
                taken.append(got)

            probe = threading.Thread(target=try_it)
            probe.start()
            probe.join(5)
            return taken == [True]

        validated = from_template._validate_network_security_config(
            {**from_template.get_network_security_config(), **NS_CHANGE}
        )
        seen: dict[str, bool] = {}
        target = from_template.config_file
        real_read_text = Path.read_text
        real_write = from_template._atomic_write_config

        def read_text(
            self: Path, encoding: str | None = None, errors: str | None = None
        ) -> str:
            if self == target:
                seen.setdefault("read", another_thread_can_take_the_lock())
            return real_read_text(self, encoding=encoding, errors=errors)

        def write(new_content: str) -> None:
            seen["write"] = another_thread_can_take_the_lock()
            real_write(new_content)

        monkeypatch.setattr(Path, "read_text", read_text)
        monkeypatch.setattr(from_template, "_atomic_write_config", write)

        from_template._save_network_security_config_immediate(validated)

        assert seen == {"read": False, "write": False}
        assert another_thread_can_take_the_lock(), "released afterwards"
