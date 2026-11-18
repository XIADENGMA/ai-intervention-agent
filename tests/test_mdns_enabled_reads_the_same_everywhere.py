"""``mdns.enabled`` means the same to the publisher and to the link builder.

The publisher (``MdnsMixin._should_enable_mdns``) read only a boolean and treated every string as
``"auto"``. The link builder (``resolve_external_base_url``) read the words ``"true"``, ``"off"``
and so on. With ``enabled = "false"`` on a LAN bind, the program announced ``ai.local`` while the
push links ignored it. Both now call ``mdns_enabled``.
"""

from __future__ import annotations

import re
from pathlib import Path
from typing import Any
from unittest.mock import MagicMock, patch

import pytest

from ai_intervention_agent.server_config import WebUIConfig, resolve_external_base_url
from ai_intervention_agent.web_ui import WebFeedbackUI
from ai_intervention_agent.web_ui_mdns_utils import mdns_enabled

REPO_ROOT = Path(__file__).resolve().parent.parent
LOOPBACK_HOSTS = ["127.0.0.1", "localhost", "::1", "[::1]", " LocalHost "]
LAN_HOSTS = ["0.0.0.0", "192.168.1.5"]
ON = [True, "true", "TRUE", " On ", "1", "yes", "enabled", 1]
OFF = [False, "false", "False", " OFF ", "0", "no", "disabled", 0]
AUTO = ["auto", "AUTO", None, "", "maybe", "None", 2]


class TestWhatEachValueMeans:
    @pytest.mark.parametrize("host", [*LOOPBACK_HOSTS, *LAN_HOSTS])
    @pytest.mark.parametrize("value", ON)
    def test_the_words_for_on_turn_it_on_on_any_host(
        self, value: Any, host: str
    ) -> None:
        assert mdns_enabled(value, host) is True

    @pytest.mark.parametrize("host", [*LOOPBACK_HOSTS, *LAN_HOSTS])
    @pytest.mark.parametrize("value", OFF)
    def test_the_words_for_off_turn_it_off_on_any_host(
        self, value: Any, host: str
    ) -> None:
        assert mdns_enabled(value, host) is False

    @pytest.mark.parametrize("value", AUTO)
    def test_every_other_value_follows_the_listen_address(self, value: Any) -> None:
        assert [mdns_enabled(value, host) for host in LOOPBACK_HOSTS] == [False] * len(
            LOOPBACK_HOSTS
        )
        assert [mdns_enabled(value, host) for host in LAN_HOSTS] == [True] * len(
            LAN_HOSTS
        )


def _link(value: Any, host: str) -> str:
    """The base URL of the link builder for a ``[mdns]`` section that holds ``value``."""
    sections = {
        "web_ui": {},
        "mdns": {"enabled": value, "hostname": "ai.local"},
        "network_security": {},
    }
    config = MagicMock()
    config.get_section.side_effect = lambda name: sections.get(name, {})
    with patch("ai_intervention_agent.server_config.get_config", return_value=config):
        return resolve_external_base_url(WebUIConfig(host=host, port=8080))


@pytest.fixture(scope="module")
def ui() -> WebFeedbackUI:
    return WebFeedbackUI(prompt="", task_id="mdns-enabled", port=19880)


class TestThePublisherAndTheLinkBuilderAgree:
    @pytest.mark.parametrize("host", ["127.0.0.1", "::1", *LAN_HOSTS])
    @pytest.mark.parametrize("value", [*ON, *OFF, *AUTO], ids=repr)
    def test_the_link_names_ai_local_exactly_when_the_publisher_runs(
        self, ui: WebFeedbackUI, value: Any, host: str
    ) -> None:
        ui.host = host
        publishes = ui._should_enable_mdns({"enabled": value})
        names_ai_local = _link(value, host) == "http://ai.local:8080"
        assert names_ai_local is publishes

    def test_a_quoted_false_no_longer_publishes_on_a_lan_bind(
        self, ui: WebFeedbackUI
    ) -> None:
        ui.host = "0.0.0.0"
        assert ui._should_enable_mdns({"enabled": "false"}) is False

    def test_no_other_code_parses_the_switch_by_hand(self) -> None:
        sources = [
            REPO_ROOT / "src" / "ai_intervention_agent" / name
            for name in ("web_ui_mdns.py", "server_config.py")
        ]
        for path in sources:
            text = path.read_text(encoding="utf-8")
            assert not re.search(r'"disabled"', text), path.name
            assert "mdns_enabled" in text, path.name
