"""``[web_ui] debug`` is documented as having no effect, because nothing reads it.

``WebFeedbackUI.run`` always starts Flask with ``debug=False`` regardless of config
(``[notification] debug`` is separate and live). The key stays in old configs; docs say
it does nothing and point at ``log_level`` for more logs, like ``http_retry_delay``.

This module checks: with ``web_ui.debug = true``, ``Flask.run`` still uses
``debug=False`` and ``use_reloader=False``; config still accepts the key; configuration
pages and ``config.toml.default`` say web_ui ``debug`` has no effect while notification
``debug`` does.
"""

from __future__ import annotations

import re
import threading
from pathlib import Path
from unittest.mock import patch

import pytest

from ai_intervention_agent.config_manager import config_manager

REPO_ROOT = Path(__file__).resolve().parents[1]
CONFIG_DEFAULT = REPO_ROOT / "config.toml.default"
PAGES = {
    "en": REPO_ROOT / "docs" / "configuration.md",
    "zh-CN": REPO_ROOT / "docs" / "configuration.zh-CN.md",
}
NO_EFFECT = {"en": "Currently has no effect", "zh-CN": "目前未生效"}


def _table_row(page: str, section: str, key: str) -> str:
    """The row of ``key`` in the table under the heading of ``section`` (a heading may add a gloss)."""
    body = re.search(
        rf"^### `{section}`[^\n]*\n(.*?)(?=^### |\Z)", page, re.DOTALL | re.MULTILINE
    )
    assert body, f"the {section} section of the page is gone"
    rows = [
        line for line in body.group(1).splitlines() if line.startswith(f"| `{key}`")
    ]
    assert len(rows) == 1, f"expected one row for {section}.{key}, got {rows}"
    return rows[0]


def _template_section(section: str) -> list[str]:
    """The lines of ``[section]`` in ``config.toml.default``."""
    text = CONFIG_DEFAULT.read_text(encoding="utf-8")
    body = re.search(
        rf"^\[{section}\]\n(.*?)(?=^\[|\Z)", text, re.DOTALL | re.MULTILINE
    )
    assert body, f"[{section}] is gone from config.toml.default"
    return body.group(1).splitlines()


def _template_comment_above(section: str, key: str) -> str:
    """The comment lines directly above ``key = ...`` in ``[section]`` of the template."""
    lines = _template_section(section)
    index = next(i for i, line in enumerate(lines) if line.startswith(f"{key} ="))
    comment: list[str] = []
    for line in reversed(lines[:index]):
        if not line.startswith("#"):
            break
        comment.append(line)
    return "\n".join(reversed(comment))


def test_a_true_value_does_not_turn_flask_debug_mode_on() -> None:
    from ai_intervention_agent.web_ui import WebFeedbackUI

    config_manager.update_section("web_ui", {"debug": True}, save=False)
    try:
        assert config_manager.get_section("web_ui")["debug"] is True
        ui = WebFeedbackUI(prompt="r1074", task_id="r1074", port=19074)
        with (
            patch.object(ui.app, "run") as flask_run,
            patch.object(ui, "_start_mdns_if_needed"),
            patch.object(ui, "_stop_mdns"),
        ):
            # A worker thread: run() installs a SIGTERM handler when it is on the main one.
            runner = threading.Thread(target=ui.run, name="r1074-run")
            runner.start()
            runner.join(timeout=30)
            assert not runner.is_alive()
    finally:
        config_manager.update_section("web_ui", {"debug": False}, save=False)

    flask_run.assert_called_once()
    assert flask_run.call_args.kwargs["debug"] is False
    assert flask_run.call_args.kwargs["use_reloader"] is False


def test_the_configuration_still_accepts_and_keeps_the_key() -> None:
    try:
        config_manager.update_section("web_ui", {"debug": True}, save=False)
        assert config_manager.get_section("web_ui")["debug"] is True
    finally:
        config_manager.update_section("web_ui", {"debug": False}, save=False)
    assert "debug = false" in _template_section("web_ui")


@pytest.mark.parametrize("language", sorted(PAGES))
def test_the_page_says_the_web_ui_key_has_no_effect(language: str) -> None:
    row = _table_row(PAGES[language].read_text(encoding="utf-8"), "web_ui", "debug")
    assert NO_EFFECT[language] in row, row
    assert "`log_level`" in row, row


@pytest.mark.parametrize("language", sorted(PAGES))
def test_the_page_does_not_say_it_of_the_notification_key(language: str) -> None:
    row = _table_row(
        PAGES[language].read_text(encoding="utf-8"), "notification", "debug"
    )
    assert NO_EFFECT[language] not in row, row


def test_the_template_says_the_web_ui_key_has_no_effect() -> None:
    comment = _template_comment_above("web_ui", "debug")
    assert "Currently has no effect" in comment, comment
    assert "目前未生效" in comment, comment
    assert "log_level" in comment, comment


def test_the_template_does_not_say_it_of_the_notification_key() -> None:
    comment = _template_comment_above("notification", "debug")
    assert "no effect" not in comment and "未生效" not in comment, comment
