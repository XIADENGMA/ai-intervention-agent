"""R997 回归护栏：文档里的“输入即延长”与代码一致。

背景：README 中英文写着正在输入时倒计时自动延长、“归零也绝不打断 / never fires mid-input”。
代码（R883）是：最近 10 秒内有按键、剩余不超过 15 秒时延长 60 秒，归零时先停住；每个问题最多
``COUNTDOWN_TYPING_EXTENDS_MAX``（30）次，不占 ``COUNTDOWN_EXTENDS_MAX``（3）次手动延长；服务端拒绝
之后，网页和面板都会把已输入的内容提交出去。架构文档写了上限，同一句里却也说“绝不打断”；配置文档
没提这件事。文档与代码冲突时以代码为准：文档改成实际行为，这里把文字里的数字绑到常量上，并且不许
绝对的说法回来。
"""

from __future__ import annotations

import re
import unittest
from pathlib import Path

from ai_intervention_agent.web_ui_routes import task as task_routes

REPO = Path(__file__).resolve().parents[1]
PAGE_JS = REPO / "src" / "ai_intervention_agent" / "static" / "js" / "multi_task.js"
PANEL_JS = REPO / "packages" / "vscode" / "webview-ui.js"
ABSOLUTE = ("never fires mid-input", "never interrupt", "绝不打断")


def _read(rel: str) -> str:
    return (REPO / rel).read_text(encoding="utf-8")


def _number(source: str, name: str) -> int:
    match = re.search(rf"\b{name}\s*=\s*(\d+)(?:\s*\*\s*(\d+))?", source)
    assert match, f"{name} not found"
    value = int(match.group(1))
    return value * int(match.group(2)) if match.group(2) else value


def _sentence(text: str, pattern: str) -> str:
    match = re.search(pattern, text)
    assert match, f"no passage matches {pattern!r}"
    return match.group(0)


def _bullet(text: str, marker: str) -> str:
    start = text.index(marker)
    end = text.find("\n- ", start + 1)
    return text[start : end if end > 0 else len(text)]


class TestBothFrontEndsAgree(unittest.TestCase):
    def test_the_hold_numbers_are_the_same(self) -> None:
        page, panel = (
            PAGE_JS.read_text(encoding="utf-8"),
            PANEL_JS.read_text(encoding="utf-8"),
        )
        for name in (
            "TYPING_HOLD_IDLE_MS",
            "TYPING_HOLD_TRIGGER_S",
            "TYPING_EXTEND_MIN_GAP_MS",
        ):
            with self.subTest(name=name):
                self.assertEqual(_number(page, name), _number(panel, name))
        self.assertEqual(_number(page, "TYPING_HOLD_IDLE_MS"), 10_000)
        self.assertEqual(_number(page, "TYPING_HOLD_TRIGGER_S"), 15)

    def test_each_extension_is_a_minute_for_typing(self) -> None:
        self.assertIn(
            'JSON.stringify({ seconds: 60, reason: "typing" })',
            PAGE_JS.read_text(encoding="utf-8"),
        )
        self.assertIn(
            "JSON.stringify({ seconds: 60, reason: 'typing' })",
            PANEL_JS.read_text(encoding="utf-8"),
        )


class TestTheDocsSayWhatHappens(unittest.TestCase):
    CAP = str(task_routes.COUNTDOWN_TYPING_EXTENDS_MAX)
    MANUAL = str(task_routes.COUNTDOWN_EXTENDS_MAX)

    def _passages(self) -> dict[str, str]:
        return {
            "README.md": _bullet(_read("README.md"), "- Typing-hold"),
            "README.zh-CN.md": _bullet(_read("README.zh-CN.md"), "- 输入即延长"),
            "docs/architecture.md": _bullet(
                _read("docs/architecture.md"), "- **Typing-hold"
            ),
            "docs/architecture.zh-CN.md": _bullet(
                _read("docs/architecture.zh-CN.md"), "- **输入即延长"
            ),
            "docs/configuration.md": _sentence(
                _read("docs/configuration.md"),
                r"While you type in the answer box[^.]*\.",
            ),
            "docs/configuration.zh-CN.md": _sentence(
                _read("docs/configuration.zh-CN.md"), r"你在输入框里打字时[^。]*。"
            ),
        }

    def test_every_passage_names_the_cap(self) -> None:
        self.assertEqual(self.CAP, "30")
        for doc, passage in self._passages().items():
            with self.subTest(doc=doc):
                self.assertRegex(passage, rf"(?<!\d){self.CAP}(?!\d)")

    def test_no_passage_promises_that_it_never_sends(self) -> None:
        for doc in (
            "README.md",
            "README.zh-CN.md",
            "docs/architecture.md",
            "docs/architecture.zh-CN.md",
            "docs/configuration.md",
            "docs/configuration.zh-CN.md",
        ):
            text = _read(doc)
            for claim in ABSOLUTE:
                with self.subTest(doc=doc, claim=claim):
                    self.assertNotIn(claim, text)

    def test_the_readmes_and_the_guide_give_the_manual_quota_and_the_timings(
        self,
    ) -> None:
        passages = self._passages()
        for doc in (
            "README.md",
            "README.zh-CN.md",
            "docs/configuration.md",
            "docs/configuration.zh-CN.md",
        ):
            with self.subTest(doc=doc):
                self.assertRegex(passages[doc], rf"(?<!\d){self.MANUAL}(?!\d)")
        page = PAGE_JS.read_text(encoding="utf-8")
        idle = str(_number(page, "TYPING_HOLD_IDLE_MS") // 1000)
        trigger = str(_number(page, "TYPING_HOLD_TRIGGER_S"))
        for doc in ("docs/configuration.md", "docs/configuration.zh-CN.md"):
            for number in (idle, trigger, "60"):
                with self.subTest(doc=doc, number=number):
                    self.assertRegex(passages[doc], rf"(?<!\d){number}(?!\d)")


if __name__ == "__main__":
    unittest.main()
