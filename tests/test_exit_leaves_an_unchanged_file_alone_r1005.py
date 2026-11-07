"""R1005: a process that changed nothing leaves the config file alone when it exits.

``ConfigManager.shutdown()`` runs at interpreter exit (``atexit``) and called ``force_save()``
whether or not anything was waiting to be saved.  R751 made ``_save_config_immediate`` skip a write
whose text equals what this process last read, which covers a file that already has every key.  The
in-memory config is the file plus the defaults it lacks, though, so for a file without some keys (a
short hand-written config, a config from an older version that lacks the keys added since) the text
always differed and every exit wrote it: a three-line hand-written file came back with fifty lines
of defaults the first time any process exited, the watchers of the other processes reloaded it, and
the Web UI said the configuration file had changed when nobody had changed anything.  The
configuration docs described that write-back as what happens at exit (R795's note), against R751's
"an exiting process leaves the file alone".

``shutdown()`` now flushes only what is waiting: a scheduled save (the debounce timer) or keys not
written yet.  ``force_save()`` itself is unchanged (an explicit "save now" still writes the
in-memory config, defaults included), and a change made through the page or the API is still
written when the product exits before its debounce ran out.
"""

from __future__ import annotations

import os
import shutil
import subprocess
import sys
import threading
import tomllib
from collections.abc import Iterator
from pathlib import Path

import pytest

from ai_intervention_agent.config_manager import ConfigManager

REPO_ROOT = Path(__file__).resolve().parent.parent
TEMPLATE = REPO_ROOT / "config.toml.default"
DOCS = REPO_ROOT / "docs"

SHORT = '# mine\n[notification]\nbark_url = "https://A"\n'
CHANGED = "https://changed"


def snapshot(path: Path) -> tuple[int, int, bytes]:
    stat = path.stat()
    return stat.st_ino, stat.st_mtime_ns, path.read_bytes()


def bark_url(path: Path) -> str:
    return tomllib.loads(path.read_text(encoding="utf-8"))["notification"]["bark_url"]


def open_manager(path: Path) -> ConfigManager:
    manager = ConfigManager(str(path))
    manager.stop_file_watcher()
    manager._save_delay = 600.0
    return manager


@pytest.fixture
def short_file(tmp_path: Path) -> Path:
    path = tmp_path / "config.toml"
    path.write_text(SHORT, encoding="utf-8")
    return path


@pytest.fixture
def older_file(tmp_path: Path) -> Path:
    """The template without a key and a section, as a config from an older version would be."""
    text = TEMPLATE.read_text(encoding="utf-8")
    assert "sound_volume = 80\n" in text
    text = text.replace("sound_volume = 80\n", "")
    start = text.index("\n[mdns]")
    end = text.index("\n[", start + 1)
    path = tmp_path / "config.toml"
    path.write_text(text[:start] + text[end:], encoding="utf-8")
    return path


@pytest.fixture
def manager(short_file: Path) -> Iterator[ConfigManager]:
    manager = open_manager(short_file)
    yield manager
    with manager._lock:
        if manager._save_timer is not None:
            manager._save_timer.cancel()
            manager._save_timer = None


class TestAnExitWithoutChanges:
    def test_leaves_a_short_hand_written_file_alone(self, short_file: Path) -> None:
        before = snapshot(short_file)

        open_manager(short_file).shutdown()

        assert snapshot(short_file) == before

    def test_leaves_a_file_from_an_older_version_alone(self, older_file: Path) -> None:
        before = snapshot(older_file)

        open_manager(older_file).shutdown()

        assert snapshot(older_file) == before

    def test_of_a_real_process_leaves_it_alone(self, short_file: Path) -> None:
        before = snapshot(short_file)
        env = dict(os.environ, AI_INTERVENTION_AGENT_CONFIG_FILE=str(short_file))

        subprocess.run(
            [
                sys.executable,
                "-c",
                "from ai_intervention_agent.config_manager import config_manager",
            ],
            env=env,
            cwd=short_file.parent,
            check=True,
            timeout=60,
        )

        assert snapshot(short_file) == before

    def test_does_not_tell_another_process_about_a_change_nobody_made(
        self, short_file: Path
    ) -> None:
        watcher_owner = ConfigManager(str(short_file))
        woken = threading.Event()
        watcher_owner.register_config_change_callback(woken.set)
        watcher_owner.start_file_watcher(interval=0.05)
        try:
            open_manager(short_file).shutdown()
            assert not woken.wait(0.6)

            changer = open_manager(short_file)
            changer.update_section("notification", {"bark_url": CHANGED})
            changer.shutdown()
            assert woken.wait(10), "the probe must see a real change"
        finally:
            watcher_owner.shutdown()


class TestWhatIsWaitingIsStillWritten:
    def test_a_scheduled_save(self, manager: ConfigManager) -> None:
        manager.update_section("notification", {"bark_url": CHANGED})
        assert manager._save_timer is not None

        manager.shutdown()

        assert bark_url(manager.config_file) == CHANGED

    def test_keys_set_one_by_one(self, manager: ConfigManager) -> None:
        manager.set("notification.bark_url", CHANGED)

        manager.shutdown()

        assert bark_url(manager.config_file) == CHANGED

    def test_keys_still_pending_without_a_timer(self, manager: ConfigManager) -> None:
        manager.set("notification.bark_url", CHANGED)
        with manager._lock:
            assert manager._save_timer is not None
            manager._save_timer.cancel()
            manager._save_timer = None
        assert manager._pending_changes

        manager.shutdown()

        assert bark_url(manager.config_file) == CHANGED

    def test_nothing_more_after_the_save_ran(self, manager: ConfigManager) -> None:
        manager.update_section("notification", {"bark_url": CHANGED})
        timer = manager._save_timer
        assert timer is not None
        timer.cancel()
        timer.function(*timer.args, **timer.kwargs)
        before = snapshot(manager.config_file)

        manager.shutdown()

        assert snapshot(manager.config_file) == before


class TestTheRestIsUnchanged:
    def test_force_save_still_writes_the_defaults(self, manager: ConfigManager) -> None:
        manager.force_save()

        saved = tomllib.loads(manager.config_file.read_text(encoding="utf-8"))
        assert saved["notification"]["bark_url"] == "https://A"
        assert "sound_volume" in saved["notification"]

    def test_a_change_made_with_save_false_stays_in_memory(
        self, manager: ConfigManager
    ) -> None:
        before = snapshot(manager.config_file)
        manager.set("notification.bark_url", CHANGED, save=False)

        manager.shutdown()

        assert snapshot(manager.config_file) == before
        assert manager.get("notification.bark_url") == CHANGED


class TestTheDocsSayIt:
    @pytest.mark.parametrize(
        ("name", "said", "gone"),
        [
            (
                "configuration.md",
                "when the product exits, it writes only a change that had not been saved yet",
                "rewrites the file on exit",
            ),
            (
                "configuration.zh-CN.md",
                "进程退出时只写还没来得及保存的修改，没有改动就不碰文件",
                "产品进程退出时会把填满默认值的配置写回文件",
            ),
        ],
    )
    def test_the_configuration_guide(self, name: str, said: str, gone: str) -> None:
        text = (DOCS / name).read_text(encoding="utf-8")

        assert said in text
        assert gone not in text


def test_the_template_is_copied_untouched(tmp_path: Path) -> None:
    """Control: the template has every key, so R751 already left it alone."""
    path = tmp_path / "config.toml"
    shutil.copyfile(TEMPLATE, path)
    before = snapshot(path)

    open_manager(path).shutdown()

    assert snapshot(path) == before
