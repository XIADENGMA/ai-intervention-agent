"""The watcher test helper must replace ``config.toml`` atomically like ``ConfigManager``.

In-place ``write_text`` truncates briefly; a polling watcher can read an empty file, advance mtime,
and skip a later reload after ``os.utime`` backs the timestamp down. ``os.replace`` from a temp file
avoids torn reads.

Tests assert every observed file snapshot is complete and that the helper uses replace, not in-place write.
"""

from __future__ import annotations

import os
import sys
import threading
from pathlib import Path

import pytest

from tests.test_notification_refresh_after_reload_r792 import World


@pytest.fixture
def world(tmp_path: Path, monkeypatch: pytest.MonkeyPatch) -> World:
    return World(tmp_path, monkeypatch)


class _Reader(threading.Thread):
    """Reads ``path`` over and over and keeps every ``(content, mtime)`` pair it gets.

    The mtime comes from the open file (``fstat``), so content and mtime belong to the same file even
    if a rename lands between two reads.
    """

    def __init__(self, path: Path) -> None:
        super().__init__(daemon=True)
        self.path = path
        self.halt = threading.Event()
        self.seen: set[tuple[str, float]] = set()
        self.reads = 0

    def run(self) -> None:
        while not self.halt.is_set():
            try:
                with open(self.path, encoding="utf-8") as handle:
                    mtime = os.fstat(handle.fileno()).st_mtime
                    content = handle.read()
            except OSError:
                continue
            self.seen.add((content, mtime))
            self.reads += 1


def _state(world: World) -> tuple[str, float]:
    with open(world.path, encoding="utf-8") as handle:
        return handle.read(), os.fstat(handle.fileno()).st_mtime


@pytest.mark.skipif(
    sys.platform == "win32",
    reason="Windows refuses to rename over a file another thread has open",
)
class TestNoReaderSeesAnEditHalfMade:
    def test_every_state_a_reader_sees_is_a_finished_edit(self, world: World) -> None:
        expected = {_state(world)}
        reader = _Reader(world.path)
        reader.start()
        try:
            for volume in range(1, 301):
                world.edit(volume)
                expected.add(_state(world))
        finally:
            reader.halt.set()
            reader.join(10)

        assert not reader.is_alive()
        assert reader.reads > 0
        strange = sorted(reader.seen - expected)
        assert not strange, (
            f"{len(strange)} state(s) of config.toml were seen that no edit ever finished, "
            f"e.g. {strange[0]!r}: a reader (the config watcher) can take them for the edit"
        )

    def test_an_edit_replaces_the_file_it_does_not_rewrite_it(
        self, world: World
    ) -> None:
        before = world.path.stat().st_ino
        world.edit(20)
        assert world.path.stat().st_ino != before, (
            "World.edit rewrote config.toml in place; build the new file next to it and os.replace it"
        )
