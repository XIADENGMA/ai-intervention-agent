"""A copy that an installer wrote a few milliseconds before its source is not stale.

The Web UI serves the ``.min`` copy of a script and the ``.br`` or ``.gz`` copy of an asset only while
the copy is not older than its source. ``uv`` unpacks a wheel in parallel and gives each file the
time of its own write, so in a fresh install about a third of the copies were a few milliseconds older
than their source (10 of 28 minified and 60 of 186 compressed copies in the 1.9.1 wheel, 71 ms at
most). They counted as stale: the page loaded the source script, the asset went out without its
compressed copy, and the log named a script that an installed package does not have.

A copy is stale now when its source is more than ``COPY_MTIME_SLACK_SECONDS`` newer. A copy that is
really old stays stale, as before.
"""

from __future__ import annotations

import os
import shutil
from contextlib import closing
from pathlib import Path
from typing import Any
from unittest.mock import patch

import pytest
from flask import Flask

import ai_intervention_agent
from ai_intervention_agent.web_ui import WebFeedbackUI
from ai_intervention_agent.web_ui_routes.static import (
    COPY_MTIME_SLACK_SECONDS,
    _send_with_optional_gzip,
    copy_is_stale,
)

STATIC_DIR = Path(ai_intervention_agent.__file__).resolve().parent / "static"
FOLDERS = ("css", "js", "locales")
BASE_TIME = 1_700_000_000.0
INSTALL_GAP = 0.071
"""The largest gap between a copy and its source that a fresh ``uv`` install of the wheel showed."""
WARNING_TEXT = "stale minified asset"


class TestWhatIsStale:
    @pytest.mark.parametrize(
        "gap",
        [-3600.0, -5.0, 0.0, 0.001, INSTALL_GAP, 1.0, COPY_MTIME_SLACK_SECONDS],
    )
    def test_a_copy_that_is_new_or_a_little_old_is_fresh(self, gap: float) -> None:
        assert not copy_is_stale(BASE_TIME - gap, BASE_TIME), (
            f"a copy {gap} s older than its source is fresh"
        )

    @pytest.mark.parametrize(
        "gap",
        [COPY_MTIME_SLACK_SECONDS + 0.001, COPY_MTIME_SLACK_SECONDS + 1, 60.0, 3600.0],
    )
    def test_a_copy_that_is_much_older_is_stale(self, gap: float) -> None:
        assert copy_is_stale(BASE_TIME - gap, BASE_TIME), (
            f"a copy {gap} s older than its source is stale"
        )

    def test_the_slack_is_above_the_install_gap_and_below_a_real_edit(self) -> None:
        # The tests of the stale fallback make a copy 60 s older than its source.
        assert 1.0 <= COPY_MTIME_SLACK_SECONDS < 60.0, (
            "the slack is at least ten times the gap of an install, and less than the 60 s that "
            "the tests of the stale fallback use"
        )


def _app_for(directory: Path) -> Flask:
    app = Flask(__name__)

    @app.route("/<path:filename>")
    def serve(filename: str) -> Any:
        return _send_with_optional_gzip(
            directory, filename, mimetype="application/octet-stream"
        )

    return app


def _encoding_of(directory: Path, filename: str, accept: str) -> str | None:
    client = _app_for(directory).test_client()
    with closing(
        client.get(f"/{filename}", headers={"Accept-Encoding": accept})
    ) as resp:
        assert resp.status_code == 200, f"{filename} is served"
        return resp.headers.get("Content-Encoding")


def _minified_pairs(folder: Path) -> list[tuple[str, str]]:
    """``(source name, extension)`` of every source in ``folder`` that has a ``.min`` copy."""
    pairs = []
    for minified in sorted(folder.glob("*.min.*")):
        if minified.suffix in {".br", ".gz"}:
            continue
        extension = minified.suffix
        source = minified.name.replace(f".min{extension}", extension)
        if (folder / source).is_file():
            pairs.append((source, extension))
    return pairs


def _compressed_files(folder: Path) -> list[Path]:
    return sorted(path for path in folder.iterdir() if path.suffix in {".br", ".gz"})


def _set_times(folder: Path, copy_gap: float) -> None:
    """Give every file one time, and every copy ``copy_gap`` seconds less than the file it comes from."""
    for path in folder.iterdir():
        os.utime(path, (BASE_TIME, BASE_TIME))
    for path in folder.iterdir():
        is_copy = path.suffix in {".br", ".gz"} or ".min." in path.name
        if is_copy:
            os.utime(path, (BASE_TIME - copy_gap, BASE_TIME - copy_gap))


@pytest.fixture
def web_ui() -> WebFeedbackUI:
    """An object with the real ``_get_minified_file``; it needs no server."""
    ui = WebFeedbackUI.__new__(WebFeedbackUI)
    ui._stale_minified_warned.clear()
    return ui


@pytest.fixture
def copied_assets(tmp_path: Path) -> Path:
    """The real css, js and locale files of the package, in a folder the test may touch."""
    root = tmp_path / "static"
    for name in FOLDERS:
        shutil.copytree(STATIC_DIR / name, root / name)
    return root


class TestAFreshInstall:
    """Every copy of the real assets is 71 ms older than its source, as after ``uv`` unpacked them."""

    def test_the_minified_copy_is_chosen_for_every_script_and_style_sheet(
        self, copied_assets: Path, web_ui: WebFeedbackUI
    ) -> None:
        chosen = {}
        with patch("ai_intervention_agent.web_ui.logger.warning") as warn:
            for name in ("css", "js"):
                folder = copied_assets / name
                _set_times(folder, INSTALL_GAP)
                for source, extension in _minified_pairs(folder):
                    chosen[source] = web_ui._get_minified_file(
                        folder, source, extension
                    )
        assert len(chosen) >= 10, "the package ships at least ten minified assets"
        not_minified = {
            source: name for source, name in chosen.items() if ".min." not in name
        }
        assert not not_minified, "the page loads the minified copy of every asset"
        stale_warnings = [
            call for call in warn.call_args_list if WARNING_TEXT in str(call.args)
        ]
        assert not stale_warnings, "a fresh install logs no stale warning"

    def test_the_compressed_copy_is_served_for_every_asset(
        self, copied_assets: Path
    ) -> None:
        wrong: list[str] = []
        served = 0
        for name in FOLDERS:
            folder = copied_assets / name
            _set_times(folder, INSTALL_GAP)
            for copy in _compressed_files(folder):
                served += 1
                accept, expected = (
                    ("br", "br") if copy.suffix == ".br" else ("gzip", "gzip")
                )
                got = _encoding_of(folder, copy.name[: -len(copy.suffix)], accept)
                if got != expected:
                    wrong.append(f"{name}/{copy.name}: {got!r}")
        assert served >= 50, "the package ships at least fifty compressed copies"
        assert not wrong, "every compressed copy goes out with its Content-Encoding"


class TestARealEditStaysStale:
    """The check still protects a developer who edits a source and does not rebuild its copies."""

    def test_a_minified_copy_older_than_the_slack_is_not_used_and_warns_once(
        self, tmp_path: Path, web_ui: WebFeedbackUI
    ) -> None:
        (tmp_path / "app.js").write_text("// new", encoding="utf-8")
        (tmp_path / "app.min.js").write_text("// old", encoding="utf-8")
        _set_times(tmp_path, COPY_MTIME_SLACK_SECONDS + 1)
        with patch("ai_intervention_agent.web_ui.logger.warning") as warn:
            first = web_ui._get_minified_file(tmp_path, "app.js", ".js")
            second = web_ui._get_minified_file(tmp_path, "app.js", ".js")
        assert (first, second) == ("app.js", "app.js"), "the source is served"
        stale_warnings = [
            call for call in warn.call_args_list if WARNING_TEXT in str(call.args)
        ]
        assert len(stale_warnings) == 1, "one warning for the file"

    def test_a_minified_copy_just_inside_the_slack_is_used(
        self, tmp_path: Path, web_ui: WebFeedbackUI
    ) -> None:
        (tmp_path / "app.js").write_text("// new", encoding="utf-8")
        (tmp_path / "app.min.js").write_text("// min", encoding="utf-8")
        _set_times(tmp_path, COPY_MTIME_SLACK_SECONDS - 1)
        assert web_ui._get_minified_file(tmp_path, "app.js", ".js") == "app.min.js"

    @pytest.mark.parametrize(("suffix", "accept"), [(".br", "br"), (".gz", "gzip")])
    def test_a_compressed_copy_older_than_the_slack_is_not_served(
        self, tmp_path: Path, suffix: str, accept: str
    ) -> None:
        (tmp_path / "app.js").write_text("// new", encoding="utf-8")
        (tmp_path / f"app.js{suffix}").write_bytes(b"old bytes")
        _set_times(tmp_path, COPY_MTIME_SLACK_SECONDS + 1)
        assert _encoding_of(tmp_path, "app.js", accept) is None, (
            "an old copy gives way to the source"
        )

    def test_a_copy_whose_age_cannot_be_read_gives_way_to_the_source(
        self, tmp_path: Path, monkeypatch: pytest.MonkeyPatch
    ) -> None:
        (tmp_path / "app.js").write_text("// source", encoding="utf-8")
        (tmp_path / "app.js.gz").write_bytes(b"copy bytes")
        real_stat = Path.stat

        def failing_stat(self: Path, *args: Any, **kwargs: Any) -> os.stat_result:
            if self.name == "app.js":
                raise OSError("the source cannot be read")
            return real_stat(self, *args, **kwargs)

        monkeypatch.setattr(Path, "stat", failing_stat)
        assert _encoding_of(tmp_path, "app.js", "gzip") is None, (
            "a copy of unknown age is not served"
        )

    @pytest.mark.parametrize(("suffix", "accept"), [(".br", "br"), (".gz", "gzip")])
    def test_a_compressed_copy_just_inside_the_slack_is_served(
        self, tmp_path: Path, suffix: str, accept: str
    ) -> None:
        (tmp_path / "app.js").write_text("// new", encoding="utf-8")
        (tmp_path / f"app.js{suffix}").write_bytes(b"copy bytes")
        _set_times(tmp_path, COPY_MTIME_SLACK_SECONDS - 1)
        assert _encoding_of(tmp_path, "app.js", accept) == accept
