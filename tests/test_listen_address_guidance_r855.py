"""The Web UI listen address comes from ``network_security.bind_interface``, not ``web_ui.host``.

``get_web_ui_config`` uses env ``AI_INTERVENTION_AGENT_WEB_UI_HOST``, then ``bind_interface``, then a
fallback key that the merged defaults always populate, so ``web_ui.host`` never wins. This file pins
resolver order and that user-facing copy points at ``bind_interface``. Setting ``web_ui.host`` alone
does not change where the server listens.

After the cutover the Python resolver and its modules are gone. This file keeps the tests of the locales, the guides and the default config, which stay.
"""

from __future__ import annotations

import json
import re
import unittest
from collections.abc import Iterator
from pathlib import Path

REPO = Path(__file__).resolve().parent.parent
PACKAGE = REPO / "src" / "ai_intervention_agent"
ENV_HOST = "AI_INTERVENTION_AGENT_WEB_UI_HOST"
DEAD_KEY = "web_ui.host"
LIVE_KEY = "network_security.bind_interface"

WEB_LOCALES = PACKAGE / "static" / "locales"
PANEL_LOCALES = REPO / "packages" / "vscode" / "locales"
LANGS = ("en", "zh-CN", "zh-TW")


def _json_strings(value: object, where: str = "") -> Iterator[tuple[str, str]]:
    if isinstance(value, str):
        yield where, value
    elif isinstance(value, dict):
        for key, item in value.items():
            yield from _json_strings(item, f"{where}.{key}" if where else str(key))
    elif isinstance(value, list):
        for index, item in enumerate(value):
            yield from _json_strings(item, f"{where}[{index}]")


# The only sentences of the guides that may name ``web_ui.host``. Each says that the key
# decides nothing, or that the output of ``--print-config`` shows the address of the next
# start under that name. Matched against the text with its whitespace collapsed (the guides
# wrap lines).
GUIDES_ALLOWED_MENTIONS = {
    "troubleshooting.md": [r"`web_ui\.host` does not choose the listen address"],
    "troubleshooting.zh-CN.md": [r"`web_ui\.host` 不决定监听地址"],
    "configuration.md": [
        r"The server never reads `web_ui\.host` for this, so setting it alone does \*\*not\*\* change the listen address",
        r'`web_ui\.host = "0\.0\.0\.0"` does not open the Web UI to the network',
        r"In that output, `web_ui\.host` is the address that the next start listens on",
    ],
    "configuration.zh-CN.md": [
        r"服务端从不为此读取 `web_ui\.host`，所以只改它 \*\*不会\*\*改变监听地址",
        r'`web_ui\.host = "0\.0\.0\.0"` 不会让 Web UI 对网络开放',
        r"输出里的 `web_ui\.host` 是下次启动时监听的地址",
    ],
}


class TestNothingSendsPeopleToTheDeadKey(unittest.TestCase):
    def test_no_locale_string_names_web_ui_host(self) -> None:
        offenders = []
        for folder in (WEB_LOCALES, PANEL_LOCALES):
            for lang in LANGS:
                path = folder / f"{lang}.json"
                data = json.loads(path.read_text(encoding="utf-8"))
                offenders += [
                    f"{path.relative_to(REPO)}: {where}"
                    for where, text in _json_strings(data)
                    if DEAD_KEY in text
                ]
        self.assertEqual(offenders, [])

    def test_the_bark_hint_of_the_page_and_the_panel_names_the_live_key(self) -> None:
        for folder, section in (
            (WEB_LOCALES, ("settings",)),
            (PANEL_LOCALES, ("settings", "bark")),
        ):
            for lang in LANGS:
                with self.subTest(folder=folder.parent.name, lang=lang):
                    data = json.loads((folder / f"{lang}.json").read_text("utf-8"))
                    for part in section:
                        data = data[part]
                    text = data["baseUrlSuggestLan"]
                    self.assertIn(LIVE_KEY, text)
                    # still offers the other fix: put the LAN address into external_base_url
                    self.assertIn("web_ui.external_base_url", text)

    def test_the_guides_name_web_ui_host_only_to_say_it_decides_nothing(self) -> None:
        guides = [
            REPO / "README.md",
            REPO / "README.zh-CN.md",
            *sorted((REPO / "docs").glob("configuration*.md")),
            *sorted((REPO / "docs").glob("troubleshooting*.md")),
            *sorted((REPO / "docs").glob("deployment*.md")),
        ]
        for path in guides:
            with self.subTest(path.name):
                flat = " ".join(path.read_text(encoding="utf-8").split())
                allowed = GUIDES_ALLOWED_MENTIONS.get(path.name, [])
                covered = sum(len(re.findall(pattern, flat)) for pattern in allowed)
                self.assertEqual(
                    flat.count(DEAD_KEY),
                    covered,
                    f"{path.name} names web_ui.host outside a sentence that says it decides nothing",
                )
                for pattern in allowed:
                    self.assertTrue(re.search(pattern, flat), pattern)

    def test_the_configuration_guides_say_that_web_ui_host_alone_changes_nothing(
        self,
    ) -> None:
        for name, phrase, row_phrase in (
            (
                "configuration.md",
                "does **not** change the listen address",
                "Not the listen address",
            ),
            ("configuration.zh-CN.md", "**不会**改变监听地址", "不是监听地址"),
        ):
            with self.subTest(name):
                text = (REPO / "docs" / name).read_text(encoding="utf-8")
                self.assertIn(phrase, text)
                rows = [row for row in text.split("\n") if row.startswith("| `host`")]
                self.assertEqual(len(rows), 1)
                self.assertIn(row_phrase, rows[0])
                self.assertIn(LIVE_KEY, rows[0])

    def test_the_configuration_guides_name_bind_interface_for_the_env_var(self) -> None:
        for name in ("configuration.md", "configuration.zh-CN.md"):
            with self.subTest(name):
                text = (REPO / "docs" / name).read_text(encoding="utf-8")
                rows = [
                    row for row in text.split("\n") if row.startswith(f"| `{ENV_HOST}`")
                ]
                self.assertEqual(len(rows), 1)
                self.assertIn(f"| `{LIVE_KEY}`", rows[0])

    def test_the_restart_table_lists_the_key_that_needs_a_restart(self) -> None:
        for name, marker in (
            ("configuration.md", "Read once when the process starts"),
            ("configuration.zh-CN.md", "进程启动时读取一次"),
        ):
            with self.subTest(name):
                text = (REPO / "docs" / name).read_text(encoding="utf-8")
                rows = [
                    row
                    for row in text.split("\n")
                    if row.startswith("|") and marker in row
                ]
                self.assertEqual(len(rows), 1)
                self.assertIn(LIVE_KEY, rows[0])
                self.assertNotIn(DEAD_KEY, rows[0])

    def test_the_readme_gives_the_real_default_listen_address(self) -> None:
        for name in ("README.md", "README.zh-CN.md"):
            with self.subTest(name):
                lines = [
                    line
                    for line in (REPO / name).read_text(encoding="utf-8").split("\n")
                    if line.startswith(f"export {ENV_HOST}=")
                ]
                self.assertEqual(len(lines), 1)
                self.assertIn(
                    "默认 127.0.0.1（"
                    if name.endswith("CN.md")
                    else "default 127.0.0.1 (",
                    lines[0],
                )
                self.assertNotRegex(lines[0], r"(default|默认) 0\.0\.0\.0")

    def test_the_default_config_says_which_key_decides(self) -> None:
        lines = (REPO / "config.toml.default").read_text(encoding="utf-8").split("\n")

        def comment_above(prefix: str) -> str:
            index = next(i for i, line in enumerate(lines) if line.startswith(prefix))
            block = []
            while index > 0 and lines[index - 1].startswith("#"):
                index -= 1
                block.insert(0, lines[index])
            return "\n".join(block)

        host = comment_above('host = "')
        self.assertIn("does NOT choose the listen address", host)
        self.assertIn(LIVE_KEY, host)
        self.assertIn(ENV_HOST, host)
        bind = comment_above("bind_interface = ")
        self.assertIn("the address the Web UI listens on", bind)
        self.assertIn(ENV_HOST, bind)


if __name__ == "__main__":
    unittest.main()
