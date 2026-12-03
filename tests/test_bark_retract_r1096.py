"""Bark push retraction when a feedback task ends.

A task push asks the user to answer. After answer, timeout, or cancel the notification is stale on
the phone. Bark can delete a delivered push: a second POST with the same ``id`` and ``delete = "1"``
removes it (see bark-server ``route_push.go`` / ``apns/apns.go``).

With ``bark_retract`` enabled the channel tracks servers per task and sends deletes on a daemon
thread so the event loop and process exit do not wait on Bark.

Sections A–G cover push ids, ledger orderings, the provider, the manager, MCP hooks, loopback
wire tests, and the setting in config plus docs.

After the cutover the Python notifier is gone. This file keeps the tests of the default config and the guides, which stay.
"""

from __future__ import annotations

import tomllib
from pathlib import Path

import pytest

REPO = Path(__file__).resolve().parent.parent


# --------------------------------------------------------------------------------------------------
# G. The setting, the documents, and a module without I/O
# --------------------------------------------------------------------------------------------------
class TestTheSetting:
    def test_the_template_has_it_off(self) -> None:
        template = tomllib.loads((REPO / "config.toml.default").read_text("utf-8"))
        assert template["notification"]["bark_retract"] is False

    @pytest.mark.parametrize("name", ["configuration.md", "configuration.zh-CN.md"])
    def test_the_documents_name_what_the_user_needs_to_know(self, name: str) -> None:
        text = (REPO / "docs" / name).read_text("utf-8")
        row = next(
            line for line in text.splitlines() if line.startswith("| `bark_retract`")
        )
        for needed in ("1.5.2", "2.2.5", "`id`", "`false`"):
            assert needed in row, (name, needed)
        assert "Background App Refresh" in row or "后台 App 刷新" in row

    def test_the_template_comment_names_the_versions(self) -> None:
        lines = (REPO / "config.toml.default").read_text("utf-8").splitlines()
        at = lines.index("bark_retract = false")
        comment = "\n".join(lines[max(at - 5, 0) : at])
        for needed in ("1.5.2", "2.2.5", "Background App Refresh"):
            assert needed in comment
