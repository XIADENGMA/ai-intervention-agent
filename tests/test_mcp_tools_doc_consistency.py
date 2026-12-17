r"""``docs/mcp_tools{,.zh-CN}.md`` 中加粗的 ``MAX_*`` 数字须与 Rust 常量一致。

断言 ``**<N>**`` 子串出现；改常量须同步改两份文档。

常量在 ``crates/ai-intervention-agent/src/mcp/options.rs`` 与 ``constants.rs``，工具元数据
（tags）在 ``crates/ai-intervention-agent/src/mcp/handshake/tool.json``。该文件是 Python 版
（1.9.2）握手的抓取，里面的版本号不随发布变化；服务端回答 ``tools/list`` 时由
``mcp/protocol.rs`` 的 ``tool_entry`` 换成本次构建的版本，来源是 ``Cargo.toml``。（切换到
Rust 之前，这些来自 ``server_config``、``task_constants`` 和 FastMCP 对象。）
"""

from __future__ import annotations

import json
import re
import tomllib
import unittest
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parent.parent
CRATE = REPO_ROOT / "crates" / "ai-intervention-agent"
OPTIONS_RS = CRATE / "src" / "mcp" / "options.rs"
CONSTANTS_RS = CRATE / "src" / "constants.rs"
TOOL_JSON = CRATE / "src" / "mcp" / "handshake" / "tool.json"
PROTOCOL_RS = CRATE / "src" / "mcp" / "protocol.rs"
CARGO_TOML = REPO_ROOT / "Cargo.toml"


def _constant(path: Path, name: str) -> int:
    """The value of ``pub const NAME: usize = 1_000_000;`` in a Rust source file."""
    source = path.read_text(encoding="utf-8")
    match = re.search(rf"pub const {name}: usize = ([0-9_]+);", source)
    assert match is not None, f"{path.name} has no constant {name} of one number"
    return int(match.group(1).replace("_", ""))


MAX_MESSAGE_LENGTH = _constant(OPTIONS_RS, "MAX_MESSAGE_LENGTH")
MAX_OPTION_LENGTH = _constant(OPTIONS_RS, "MAX_OPTION_LENGTH")
LOOP_ID_MAX_LENGTH = _constant(CONSTANTS_RS, "LOOP_ID_MAX_LENGTH")
LOOP_LABEL_MAX_LENGTH = _constant(CONSTANTS_RS, "LOOP_LABEL_MAX_LENGTH")
LOOP_TEXT_MAX_LENGTH = _constant(CONSTANTS_RS, "LOOP_TEXT_MAX_LENGTH")
HEADER_LABEL_MAX_LENGTH = _constant(CONSTANTS_RS, "HEADER_LABEL_MAX_LENGTH")
PLACEHOLDER_MAX_LENGTH = _constant(CONSTANTS_RS, "PLACEHOLDER_MAX_LENGTH")

DOC_PATHS = (
    REPO_ROOT / "docs" / "mcp_tools.md",
    REPO_ROOT / "docs" / "mcp_tools.zh-CN.md",
)


def _tool() -> dict:
    """The tool definition the Rust server answers ``tools/list`` with."""
    return json.loads(TOOL_JSON.read_text(encoding="utf-8"))


class TestMcpToolsDocLimitsMatchCode(unittest.TestCase):
    """``docs/mcp_tools*.md`` 必须出现当前的 MAX_* 数字（项目惯例：``**<N>**`` 加粗）。"""

    def test_docs_mention_max_message_length(self) -> None:
        token = f"**{MAX_MESSAGE_LENGTH}**"
        for path in DOC_PATHS:
            self.assertTrue(path.exists(), f"missing doc: {path}")
            text = path.read_text(encoding="utf-8")
            self.assertIn(
                token,
                text,
                f"{path.relative_to(REPO_ROOT)}: missing **{MAX_MESSAGE_LENGTH}** "
                f"reference (options.rs MAX_MESSAGE_LENGTH = "
                f"{MAX_MESSAGE_LENGTH}). Update doc or update the constant.",
            )

    def test_docs_mention_max_option_length(self) -> None:
        token = f"**{MAX_OPTION_LENGTH}**"
        for path in DOC_PATHS:
            self.assertTrue(path.exists(), f"missing doc: {path}")
            text = path.read_text(encoding="utf-8")
            self.assertIn(
                token,
                text,
                f"{path.relative_to(REPO_ROOT)}: missing **{MAX_OPTION_LENGTH}** "
                f"reference (options.rs MAX_OPTION_LENGTH = "
                f"{MAX_OPTION_LENGTH}). Update doc or update the constant.",
            )

    def test_no_other_4_or_5_digit_length_constants_lurking(self) -> None:
        r"""Sanity 守门：docs 里不应该出现非 MAX_MESSAGE_LENGTH 的 5 位长度数字。

        如果未来有人加 ``**12345**`` 这样的别的硬编码长度限制（误以为这是
        新约定），这个测试可以在 review 阶段暴露：列出所有形如 ``**N**``
        的 4-5 位整数 token，要求每一个都在 ``ALLOWED`` 白名单里（且
        白名单只列出确知合法的 server_config 常量）。
        """
        # 文档里允许加粗的长度类整数（须与 Rust 常量一致）。
        allowed = {
            str(MAX_MESSAGE_LENGTH),  # 1000000
            str(MAX_OPTION_LENGTH),  # 10000
            "240",  # frontend_countdown 默认值
            "3600",  # frontend_countdown 上限
            "7200",  # backend_max_wait 上限
            "10",  # frontend / backend 下限
            # Agent-mode 字段长度上限（constants.rs）
            str(HEADER_LABEL_MAX_LENGTH),  # 16: header_label chip 最长字符数
            str(PLACEHOLDER_MAX_LENGTH),  # 200: feedback_placeholder 最长字符数
            # Loop 相关字段长度上限（constants.rs）
            str(LOOP_ID_MAX_LENGTH),  # 64: loop_id 最长字符数
            str(LOOP_TEXT_MAX_LENGTH),  # 500: loop_objective / success_criteria
            str(LOOP_LABEL_MAX_LENGTH),  # 32: loop_phase / iteration_label
        }
        # 匹配 2–7 位加粗整数（覆盖 MAX_MESSAGE_LENGTH=1_000_000）
        bold_int_re = re.compile(r"\*\*(\d{2,7})\*\*")
        for path in DOC_PATHS:
            text = path.read_text(encoding="utf-8")
            unexpected = [m for m in bold_int_re.findall(text) if m not in allowed]
            self.assertFalse(
                unexpected,
                f"{path.relative_to(REPO_ROOT)}: bold integer tokens not in the "
                f"sync'd-with-code whitelist: {sorted(set(unexpected))}. "
                f"Either add the constant to the Rust sources and "
                f"extend ALLOWED here, or remove the magic number from the doc.",
            )


class TestMcpToolsDocMetadataMatchesCode(unittest.TestCase):
    """工具元数据变更时，LLM-facing docs 必须同步。"""

    def test_docs_mention_interactive_feedback_tags(self) -> None:
        tool = _tool()
        self.assertEqual(tool["name"], "interactive_feedback")
        tags = set(tool["_meta"]["fastmcp"]["tags"])
        self.assertEqual(tags, {"human-in-the-loop", "feedback", "approval"})

        for path in DOC_PATHS:
            text = path.read_text(encoding="utf-8")
            for tag in sorted(tags):
                self.assertIn(
                    tag,
                    text,
                    f"{path.relative_to(REPO_ROOT)}: missing FastMCP tag {tag!r}",
                )

    def test_docs_explain_no_fastmcp_decorator_timeout(self) -> None:
        tool = _tool()
        # a decorator timeout would be a key of the tool; ``timeout`` is only an argument
        self.assertNotIn("timeout", tool)
        self.assertNotIn("timeout", tool["_meta"]["fastmcp"])

        for path in DOC_PATHS:
            text = path.read_text(encoding="utf-8")
            self.assertIn("FastMCP", text)
            self.assertIn("timeout", text)

    def test_docs_mention_tool_level_version(self) -> None:
        # The capture keeps the version of the Python release. The server answers with the
        # version of its own build, which is the one of Cargo.toml (a Rust test pins the answer).
        fastmcp = _tool()["_meta"]["fastmcp"]
        self.assertEqual(fastmcp["versions"], [fastmcp["version"]])
        protocol = PROTOCOL_RS.read_text(encoding="utf-8")
        self.assertIn(
            'pub const SERVER_VERSION: &str = env!("CARGO_PKG_VERSION");', protocol
        )
        for key, value in (
            ("versions", "json!([SERVER_VERSION])"),
            ("version", "json!(SERVER_VERSION)"),
        ):
            self.assertIn(f'fastmcp.insert("{key}".to_owned(), {value});', protocol)
        workspace = tomllib.loads(CARGO_TOML.read_text(encoding="utf-8"))
        self.assertRegex(
            workspace["workspace"]["package"]["version"], r"^\d+\.\d+\.\d+$"
        )

        for path in DOC_PATHS:
            text = path.read_text(encoding="utf-8")
            self.assertIn("version", text)


if __name__ == "__main__":
    unittest.main()
