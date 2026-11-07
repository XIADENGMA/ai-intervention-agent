"""R964 回归护栏：``external_base_url`` 写成 ``0.0.0.0`` / ``::`` 时，不再被当成手机能打开的地址。

背景：故障排查文档第 8 节写着“``0.0.0.0`` **不是**合法的 ``external_base_url``——它是服务端
‘绑定到所有接口’的通配符；诊断面板会用同一条 loopback 警告把它驳回”。可判断用的
``is_loopback_url`` 只认 ``localhost`` / ``127.0.0.0/8`` / ``::1``：``external_base_url =
"http://0.0.0.0:8080"`` 时，``/api/system/network-base-url-status`` 回 ``recommendation: "ok"``，
设置里显示“当前 base_url：http://0.0.0.0:8080（手机端 Bark 点击通知可正常跳转）”，Bark 推送
带着 ``http://0.0.0.0:8080/?task_id=…`` 发到手机上，点了打不开。

现在 ``is_loopback_url`` 把未指定地址（``0.0.0.0``、``::``）也算进去；它的三个调用方（对外
地址解析、地址检测接口、Bark 点击链接）问的都是“另一台设备能不能打开”。同一节里引用的
诊断文字也是旧版本的（``OK: Click target = …``、``Loopback detected — …``、``Cannot detect any
LAN IP``，中文版的按钮名“复制 LAN URL”），``bark_action = "default"`` 也不是一个取值（默认是
``"none"``）；现在两种语言都照界面上的文字写。
"""

from __future__ import annotations

import json
import re
import unittest
from pathlib import Path
from typing import Any
from unittest.mock import MagicMock, patch

from ai_intervention_agent.notification_manager import (
    NotificationEvent,
    NotificationTrigger,
    NotificationType,
)
from ai_intervention_agent.notification_providers import BarkNotificationProvider
from ai_intervention_agent.server_config import is_loopback_url

REPO_ROOT = Path(__file__).resolve().parents[1]
LAN = "http://192.168.1.42:8080"


class TestTheWildcardIsNoAddressForAPhone(unittest.TestCase):
    def test_unspecified_addresses_count(self) -> None:
        for url in (
            "http://0.0.0.0:8080",
            "http://0.0.0.0",
            "https://0.0.0.0:8443/path",
            "http://[::]:8080",
        ):
            with self.subTest(url=url):
                self.assertTrue(is_loopback_url(url))

    def test_loopback_still_counts_and_reachable_addresses_do_not(self) -> None:
        self.assertTrue(is_loopback_url("http://127.0.0.1:8080"))
        self.assertTrue(is_loopback_url("http://[::1]:8080"))
        for url in (LAN, "http://10.0.0.5:8080", "https://ai.example.com", ""):
            with self.subTest(url=url):
                self.assertFalse(is_loopback_url(url))


def _config(external: str) -> MagicMock:
    sections = {
        "web_ui": {"external_base_url": external, "port": 8080},
        "mdns": {"enabled": False},
        "network_security": {"bind_interface": "127.0.0.1"},
    }
    cfg = MagicMock()
    cfg.get_section.side_effect = lambda name: sections.get(name, {})
    return cfg


class TestTheStatusEndpoint(unittest.TestCase):
    @classmethod
    def setUpClass(cls) -> None:
        from ai_intervention_agent.web_ui import WebFeedbackUI

        ui = WebFeedbackUI(prompt="r964", task_id="r964", port=19964)
        ui.app.config["TESTING"] = True
        ui.limiter.enabled = False
        cls.client = ui.app.test_client()

    def _status(self, external: str, lan: str = LAN) -> dict[str, Any]:
        cfg = _config(external)
        with (
            patch("ai_intervention_agent.server_config.get_config", return_value=cfg),
            patch(
                "ai_intervention_agent.web_ui_routes.system.get_config",
                return_value=cfg,
            ),
            patch(
                "ai_intervention_agent.server_config.suggest_lan_base_url",
                return_value=lan,
            ),
        ):
            body = self.client.get("/api/system/network-base-url-status").get_json()
        return {
            k: body[k]
            for k in ("is_loopback", "external_safe_base_url", "recommendation")
        }

    def test_the_wildcard_is_answered_with_the_lan_suggestion(self) -> None:
        for external in ("http://0.0.0.0:8080", "http://[::]:8080"):
            with self.subTest(external=external):
                self.assertEqual(
                    self._status(external),
                    {
                        "is_loopback": True,
                        "external_safe_base_url": "",
                        "recommendation": "configure_external_base_url",
                    },
                )

    def test_without_a_lan_address_it_asks_to_bind_one(self) -> None:
        self.assertEqual(
            self._status("http://0.0.0.0:8080", lan="")["recommendation"],
            "bind_lan_interface",
        )

    def test_a_lan_address_is_still_ok(self) -> None:
        self.assertEqual(
            self._status(LAN),
            {
                "is_loopback": False,
                "external_safe_base_url": LAN,
                "recommendation": "ok",
            },
        )


def _bark_body(*, action: str, template: str, metadata: dict[str, str]) -> dict:
    cfg = MagicMock()
    cfg.bark_url = "https://api.day.app/push"
    cfg.bark_device_key = "device-key-stub"
    cfg.bark_icon = ""
    cfg.bark_action = action
    cfg.bark_url_template = template
    cfg.bark_timeout = 10
    provider = BarkNotificationProvider(cfg)
    captured: dict = {}

    def fake_post(url: str, json: dict, timeout: int) -> MagicMock:
        captured["body"] = json
        resp = MagicMock()
        resp.status_code = 200
        resp.json.return_value = {"code": 200}
        return resp

    provider.session = MagicMock()
    provider.session.post.side_effect = fake_post
    event = NotificationEvent(
        id="evt-r964",
        title="t",
        message="m",
        trigger=NotificationTrigger.IMMEDIATE,
        types=[NotificationType.BARK],
        metadata=metadata,
    )
    assert provider.send(event)
    return captured["body"]


class TestBarkLeavesTheWildcardOut(unittest.TestCase):
    TEMPLATE = "{base_url}/?task_id={task_id}"

    def test_a_template_rendered_on_the_wildcard_sends_no_url(self) -> None:
        with self.assertLogs(
            "ai_intervention_agent.notification_providers", level="WARNING"
        ):
            body = _bark_body(
                action="url",
                template=self.TEMPLATE,
                metadata={"base_url": "http://0.0.0.0:8080", "task_id": "t1"},
            )
        self.assertNotIn("url", body)

    def test_a_wildcard_bark_action_sends_no_url(self) -> None:
        with self.assertLogs(
            "ai_intervention_agent.notification_providers", level="WARNING"
        ):
            body = _bark_body(
                action="http://0.0.0.0:8080/", template="", metadata={"task_id": "t1"}
            )
        self.assertNotIn("url", body)

    def test_a_lan_address_is_still_sent(self) -> None:
        body = _bark_body(
            action="url",
            template=self.TEMPLATE,
            metadata={"base_url": LAN, "task_id": "t1"},
        )
        self.assertEqual(body.get("url"), f"{LAN}/?task_id=t1")


def _section_8(path: Path) -> str:
    text = path.read_text("utf-8")
    start = text.index("\n## 8. ")
    return text[start : text.index("\n## 9. ", start)]


def _base_url_texts(locale: str) -> tuple[dict[str, str], dict[str, str]]:
    web = json.loads(
        (
            REPO_ROOT
            / "src"
            / "ai_intervention_agent"
            / "static"
            / "locales"
            / f"{locale}.json"
        ).read_text("utf-8")
    )["settings"]
    panel = json.loads(
        (REPO_ROOT / "packages" / "vscode" / "locales" / f"{locale}.json").read_text(
            "utf-8"
        )
    )["settings"]["bark"]
    pick = lambda d: {k: v for k, v in d.items() if k.startswith("baseUrl")}  # noqa: E731
    return pick(web), pick(panel)


class TestTheTroubleshootingQuotesTheScreen(unittest.TestCase):
    CASES = (
        ("troubleshooting.md", "en", ("Current base_url", "No ", "Suggested fix")),
        ("troubleshooting.zh-CN.md", "zh-CN", ("当前 base_url", "未", "推荐配置")),
    )

    def test_each_quoted_status_begins_a_text_of_the_web_page_and_the_panel(
        self,
    ) -> None:
        for name, locale, starts in self.CASES:
            section = _section_8(REPO_ROOT / "docs" / name)
            quotes = [
                q
                for q in re.findall(r"`([^`]+)`", section.replace("\n     ", " "))
                if q.startswith(starts)
            ]
            web, panel = _base_url_texts(locale)
            with self.subTest(doc=name):
                self.assertGreaterEqual(len(quotes), 5, quotes)
            for quote in quotes:
                lead = quote.replace("<url>", "{url}").split("…", 1)[0].rstrip()
                with self.subTest(doc=name, quote=quote):
                    self.assertTrue(any(v.startswith(lead) for v in web.values()))
                    self.assertTrue(any(v.startswith(lead) for v in panel.values()))

    def test_the_button_is_named_as_on_screen(self) -> None:
        for name, locale, _starts in self.CASES:
            section = _section_8(REPO_ROOT / "docs" / name)
            web, panel = _base_url_texts(locale)
            with self.subTest(doc=name):
                self.assertEqual(web["baseUrlCopyLan"], panel["baseUrlCopyLan"])
                self.assertIn(f"**{web['baseUrlCopyLan']}**", section)

    def test_the_channel_table_lists_the_wildcard_among_the_suppressed(self) -> None:
        for name, _locale, _starts in self.CASES:
            text = (REPO_ROOT / "docs" / name).read_text("utf-8")
            start = text.index("\n## 4. ")
            bark_row = next(
                line
                for line in text[start : text.index("\n## 5. ", start)].splitlines()
                if line.startswith("| **Bark**")
            )
            with self.subTest(doc=name):
                self.assertIn("`0.0.0.0`", bark_row)
                self.assertIn("`::`", bark_row)

    def test_bark_action_is_named_by_a_value_it_takes(self) -> None:
        for name, _locale, _starts in self.CASES:
            section = _section_8(REPO_ROOT / "docs" / name)
            with self.subTest(doc=name):
                self.assertNotIn('"default"', section)
                self.assertIn('bark_action = "none"', section.replace("\n   ", " "))


if __name__ == "__main__":
    unittest.main()
