"""未配置 ``bind_interface`` 时 Web UI 默认只监听 ``127.0.0.1``，不再绑定 ``0.0.0.0``。

旧默认会在内网各网卡上监听。现由 ``DEFAULT_BIND_INTERFACE`` 统一默认值；显式配置与环境变量优先。
已有配置文件里写过的地址不受影响。

矩阵：A 默认值出处；B 读配置；C ``get_web_ui_config``；D mDNS/Bark 链接；E 文档与模板；F 真实进程。
各用例 docstring 记旧代码预期；无该常量时把 import 换成 ``DEFAULT_BIND_INTERFACE = None``。

After the cutover the Python product and the page scripts are gone. This file keeps the tests that read files that stay: the page template, the stylesheets, the locales, the guides and the VS Code panel.
"""

from __future__ import annotations

import re
from pathlib import Path

import pytest

REPO = Path(__file__).resolve().parent.parent
TEMPLATE = REPO / "config.toml.default"
ENV_HOST = "AI_INTERVENTION_AGENT_WEB_UI_HOST"

LOOPBACK = "127.0.0.1"
WILDCARD = "0.0.0.0"


# ---- E. 文档 ----------------------------------------------------------------------------------

# 不写“默认值”的历史记录：贡献者指南、性能审计、CHANGELOG
GUIDES = [
    REPO / "README.md",
    REPO / "README.zh-CN.md",
    *sorted(
        path
        for path in (REPO / "docs").glob("*.md")
        if not path.name.startswith(("contributor-guide", "perf-audit"))
    ),
]

STALE_DEFAULT = [
    r"default `0\.0\.0\.0`",
    r"default \"0\.0\.0\.0\"",
    r"默认 `0\.0\.0\.0`",
    r"默认 \"0\.0\.0\.0\"",
    r"(default|默认) 0\.0\.0\.0",
    r"listens on all interfaces unless",
    r"默认监听所有网卡",
    r"Web UI 默认监听所有",
]


def _row(path: Path, prefix: str) -> str:
    rows = [
        r for r in path.read_text(encoding="utf-8").split("\n") if r.startswith(prefix)
    ]
    assert len(rows) == 1, (path.name, prefix, len(rows))
    return rows[0]


def _section(path: Path, heading: str) -> str:
    text = path.read_text(encoding="utf-8")
    start = text.index(f"\n{heading}\n")
    end = text.find("\n## ", start + 1)
    return text[start : end if end != -1 else len(text)]


class TestTheGuidesSayTheNewDefault:
    @pytest.mark.parametrize(
        ("name", "rule_start", "default_words"),
        [
            (
                "configuration.md",
                "- The MCP server starts the Web UI on the env var",
                "(default `127.0.0.1`",
            ),
            (
                "configuration.zh-CN.md",
                "- MCP 服务端启动 Web UI 时的监听地址：",
                "（默认 `127.0.0.1`",
            ),
        ],
    )
    def test_the_host_selection_rule_and_the_rows_give_it(
        self, name: str, rule_start: str, default_words: str
    ) -> None:
        """旧代码：``(default `0.0.0.0`)``。"""
        path = REPO / "docs" / name

        assert default_words in _row(path, rule_start)
        assert default_words in _row(path, "| `host`")
        cells = [cell.strip() for cell in _row(path, "| `bind_interface`").split("|")]
        assert cells[3] == f"`{LOOPBACK}`"

    def test_no_guide_still_gives_the_wildcard_as_the_default(self) -> None:
        """旧代码：configuration、troubleshooting、两份 README 里都有。"""
        offenders = [
            f"{path.relative_to(REPO)}: {pattern}"
            for path in GUIDES
            for pattern in STALE_DEFAULT
            if re.search(pattern, path.read_text(encoding="utf-8"))
        ]
        assert offenders == []

    @pytest.mark.parametrize(
        ("name", "heading"),
        [
            ("configuration.md", "## Recommended iPhone setup: Shortcuts + Bark"),
            ("configuration.zh-CN.md", "## iPhone 推荐用法：快捷指令 + Bark"),
        ],
    )
    def test_the_iphone_setup_starts_with_making_the_web_ui_reachable(
        self, name: str, heading: str
    ) -> None:
        """旧代码：没有这一段（默认就监听所有网卡）。"""
        section = _section(REPO / "docs" / name, heading)
        first_steps = section[: section.index("\n1. ")]

        assert "network_security.bind_interface" in first_steps
        assert f'"{WILDCARD}"' in first_steps
        assert LOOPBACK in first_steps

    def test_the_guides_say_which_installs_keep_their_old_address(self) -> None:
        """早先版本生成的 config.toml 里写着 0.0.0.0，不改就不变：配置指南里要说。"""
        for name, words in (
            ("configuration.md", f'`bind_interface = "{WILDCARD}"` written in it'),
            ("configuration.zh-CN.md", f'`bind_interface = "{WILDCARD}"`，不改这一行'),
        ):
            assert words in (REPO / "docs" / name).read_text(encoding="utf-8"), name

    @pytest.mark.parametrize(
        ("name", "line_start"),
        [
            ("workflow.md", "- Open (local):"),
            ("workflow.zh-CN.md", "- 打开（本机）："),
        ],
    )
    def test_the_workflow_guide_says_the_lan_addresses_need_the_key(
        self, name: str, line_start: str
    ) -> None:
        """旧代码：只列出 ``ai.local`` 和局域网 IP，没说要先改监听地址。"""
        line = _row(REPO / "docs" / name, line_start)

        assert "network_security.bind_interface" in line
        assert f'"{WILDCARD}"' in line
        assert line.index("network_security.bind_interface") < line.index("ai.local")

    def test_the_readmes_name_the_default_next_to_the_env_var(self) -> None:
        for name, words in (
            ("README.md", "default 127.0.0.1 (this computer only)"),
            ("README.zh-CN.md", "默认 127.0.0.1（只有本机）"),
        ):
            line = _row(REPO / name, f"export {ENV_HOST}=")
            assert words in line, name

    def test_the_template_comment_names_the_default(self) -> None:
        lines = TEMPLATE.read_text(encoding="utf-8").split("\n")
        index = next(
            i for i, line in enumerate(lines) if line.startswith("bind_interface = ")
        )
        block: list[str] = []
        for line in reversed(lines[:index]):
            if not line.startswith("#"):
                break
            block.append(line)
        comment = "\n".join(reversed(block))

        assert "127.0.0.1=this computer only, the default" in comment
        assert lines[index] == f'bind_interface = "{LOOPBACK}"'
