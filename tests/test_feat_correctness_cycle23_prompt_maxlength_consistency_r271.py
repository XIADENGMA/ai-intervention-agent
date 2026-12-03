"""``resubmit_prompt`` / ``prompt_suffix`` 字符上限三处一致。

1. ``PROMPT_TEXT_MAX_LENGTH``（Rust 权威值，``config/prompt_switching.rs``）
2. Web UI ``<textarea maxlength>``
3. VS Code webview ``<textarea maxlength>``

三处必须等于 ``PROMPT_TEXT_MAX_LENGTH``（100_000）。

切换到 Rust 之前还有第四处，OpenAPI ``maxLength``（Python 路由文件的 docstring）。那个文件
已不在仓库里，Rust 没有对应的 OpenAPI 文本，所以那一处的用例随它移除。权威值原来是
``server_config.PROMPT_MAX_LENGTH``。
"""

from __future__ import annotations

import re
import unittest
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parent.parent
PROMPT_SWITCHING_RS = (
    REPO_ROOT
    / "crates"
    / "ai-intervention-agent"
    / "src"
    / "config"
    / "prompt_switching.rs"
)
WEB_UI_HTML = REPO_ROOT / "src" / "ai_intervention_agent" / "templates" / "web_ui.html"
VSCODE_WEBVIEW = REPO_ROOT / "packages" / "vscode" / "webview.ts"

EXPECTED_MAX_LENGTH = 100_000


def _extract_server_config_max_length() -> int:
    text = PROMPT_SWITCHING_RS.read_text(encoding="utf-8")
    match = re.search(
        r"^pub const PROMPT_TEXT_MAX_LENGTH: usize = ([0-9_]+);", text, re.MULTILINE
    )
    assert match is not None, (
        "cannot find ``pub const PROMPT_TEXT_MAX_LENGTH: usize = N;`` in prompt_switching.rs"
    )
    return int(match.group(1).replace("_", ""))


def _find_textarea_maxlengths(html_text: str, ids: list[str]) -> list[int]:
    """Return all ``maxlength=`` values found on textareas whose id matches
    one of the given ids. Order preserves source occurrence."""
    pattern = re.compile(
        r'<textarea\b[^>]*?\bid="(?P<id>[^"]+)"[^>]*?\bmaxlength="(?P<val>[0-9]+)"',
        re.IGNORECASE,
    )
    found: list[int] = []
    for match in pattern.finditer(html_text):
        if match.group("id") in ids:
            found.append(int(match.group("val")))
    return found


class TestServerConfigBaseline(unittest.TestCase):
    def test_prompt_max_length_is_100000(self) -> None:
        actual = _extract_server_config_max_length()
        self.assertEqual(
            actual,
            EXPECTED_MAX_LENGTH,
            f"PROMPT_TEXT_MAX_LENGTH 必须 = {EXPECTED_MAX_LENGTH:_}, 实际 {actual:_}. "
            "若刻意调整上限，请同步更新："
            "templates/web_ui.html `<textarea maxlength>`、"
            "packages/vscode/webview.ts `<textarea maxlength>`、"
            "web_ui_routes/notification.py OpenAPI schema maxLength。",
        )


class TestWebUiHtmlMatchesBaseline(unittest.TestCase):
    def test_resubmit_prompt_and_suffix_maxlength_matches_baseline(self) -> None:
        baseline = _extract_server_config_max_length()
        html = WEB_UI_HTML.read_text(encoding="utf-8")
        maxlengths = _find_textarea_maxlengths(
            html,
            ids=[
                "feedback-resubmit-prompt",
                "feedback-prompt-suffix",
                "feedbackResubmitPrompt",
                "feedbackPromptSuffix",
            ],
        )
        self.assertGreaterEqual(
            len(maxlengths),
            2,
            "web_ui.html 必须包含至少 2 个带 maxlength 的 prompt "
            "textarea (resubmit + suffix)，否则前端无法生效字符上限。"
            f"实测发现 {len(maxlengths)} 个。",
        )
        for val in maxlengths:
            self.assertEqual(
                val,
                baseline,
                f"web_ui.html `<textarea maxlength={val}>` 与 backend "
                f"PROMPT_TEXT_MAX_LENGTH={baseline} 不一致。请改 web_ui.html。",
            )


class TestVscodeWebviewMatchesBaseline(unittest.TestCase):
    def test_resubmit_prompt_and_suffix_maxlength_matches_baseline(self) -> None:
        baseline = _extract_server_config_max_length()
        if not VSCODE_WEBVIEW.exists():
            self.skipTest("packages/vscode/webview.ts not present")
        text = VSCODE_WEBVIEW.read_text(encoding="utf-8")
        maxlengths = _find_textarea_maxlengths(
            text,
            ids=[
                "feedbackResubmitPrompt",
                "feedbackPromptSuffix",
            ],
        )
        self.assertGreaterEqual(
            len(maxlengths),
            2,
            "VS Code webview 必须包含至少 2 个带 maxlength 的 prompt "
            "textarea (resubmit + suffix)，否则扩展无法生效字符上限。"
            f"实测发现 {len(maxlengths)} 个。",
        )
        for val in maxlengths:
            self.assertEqual(
                val,
                baseline,
                f"VS Code webview `<textarea maxlength={val}>` 与 "
                f"backend PROMPT_TEXT_MAX_LENGTH={baseline} 不一致。请改 webview.ts。",
            )


class TestCrossPlatformConsistency(unittest.TestCase):
    """Cross-channel sanity: 任何渠道（web html / vscode）声明的字符
    上限相互之间必须一致，不止与 baseline 一致。"""

    def test_all_max_lengths_are_equal(self) -> None:
        web = _find_textarea_maxlengths(
            WEB_UI_HTML.read_text(encoding="utf-8"),
            ids=[
                "feedback-resubmit-prompt",
                "feedback-prompt-suffix",
                "feedbackResubmitPrompt",
                "feedbackPromptSuffix",
            ],
        )
        vsc: list[int] = []
        if VSCODE_WEBVIEW.exists():
            vsc = _find_textarea_maxlengths(
                VSCODE_WEBVIEW.read_text(encoding="utf-8"),
                ids=["feedbackResubmitPrompt", "feedbackPromptSuffix"],
            )
        all_values = set(web + vsc)
        self.assertEqual(
            len(all_values),
            1,
            "2 渠道（web HTML / vscode webview）"
            "的 prompt 字符上限必须严格一致。实测发现以下不同值："
            f"{sorted(all_values)}. 请统一两者，并对齐 prompt_switching.rs 的 "
            "PROMPT_TEXT_MAX_LENGTH。",
        )


if __name__ == "__main__":
    unittest.main()
