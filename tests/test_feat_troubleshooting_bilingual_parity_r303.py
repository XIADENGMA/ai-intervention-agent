"""``docs/troubleshooting.{md,zh-CN.md}`` 双语结构一致。

检查 H2/H3 数量与编号、关键章节、结尾 "Still stuck" 章节，以及行数差 ≤ 30%。
"""

from __future__ import annotations

import re
import unittest
from pathlib import Path

PROJECT_ROOT = Path(__file__).resolve().parent.parent
EN_PATH = PROJECT_ROOT / "docs" / "troubleshooting.md"
ZH_PATH = PROJECT_ROOT / "docs" / "troubleshooting.zh-CN.md"


def _read(p: Path) -> str:
    return p.read_text(encoding="utf-8")


def _extract_h2_titles(content: str) -> list[str]:
    """提取所有 H2 标题文本（去掉前缀 `## `）。"""
    return [
        m.group(1).strip() for m in re.finditer(r"^##\s+(.+)$", content, re.MULTILINE)
    ]


def _extract_h3_titles(content: str) -> list[str]:
    return [
        m.group(1).strip() for m in re.finditer(r"^###\s+(.+)$", content, re.MULTILINE)
    ]


def _extract_numbered_h2(content: str) -> list[int]:
    """提取所有 H2 中以数字开头的章节编号。"""
    nums: list[int] = []
    for m in re.finditer(r"^##\s+(\d+)\.\s", content, re.MULTILINE):
        nums.append(int(m.group(1)))
    return nums


# (章节号, 英文关键字, 中文关键字) — 主题词必须在对应章节标题中出现；
# 新增章节只改这一张表，编号序列由它派生
SECTION_KEYWORDS = [
    (1, "Web UI does not start", "Web UI 启动失败"),
    (2, "VS Code panel is blank", "VS Code 面板空白"),
    (3, "No question shows up", "AI 调用了"),
    (4, "No notifications", "通知没响"),
    (5, "mDNS", "mDNS"),
    (6, "Open the config file in an editor", "用编辑器打开配置文件"),
    (7, "PWA", "PWA"),
    (8, "Tapping a Bark push", "点 Bark 推送"),
    (9, "A check fails locally", "本地的检查挂了"),
    (10, "Dependency Review", "Dependency Review"),
    (11, "Extension host terminated", "Extension host terminated"),
    (12, "Open VSX publish", "Open VSX 发布"),
    (13, "Backend `/api/system/", "后端 `/api/system/"),
    (14, "code 9 and reason 'killed'", "code 9 and reason 'killed'"),
    (15, "sidebar panel is slow", "侧边栏面板打开或重新加载很慢"),
    (16, "Needs Authentication", "Needs Authentication"),
    (17, "local image", "本地图片"),
    (18, "event=server.boot", "event=server.boot"),
    (19, "cross_origin_write_blocked", "cross_origin_write_blocked"),
    (20, "MCP error -32001", "MCP error -32001"),
    (21, "stops answering while a question is waiting", "页面不响应了"),
    (22, "shows as plain text", "显示为纯文本"),
    (23, "加载配置文件失败", "加载配置文件失败"),
    (24, "shows a sign-in page", "显示登录页"),
    (25, "has no colors", "没有颜色"),
    (26, "the wasm32 target is not installed", "the wasm32 target is not installed"),
]


# ============================================================
# #1 + #3: H2 / H3 数量必须相同
# ============================================================
class TestHeadingCountParity(unittest.TestCase):
    def test_h2_count_same(self) -> None:
        en_h2 = _extract_h2_titles(_read(EN_PATH))
        zh_h2 = _extract_h2_titles(_read(ZH_PATH))
        self.assertEqual(
            len(en_h2),
            len(zh_h2),
            f"troubleshooting H2 count 不一致 (en {len(en_h2)} vs "
            f"zh-CN {len(zh_h2)}) — 检查单语漏译/漏更新\n"
            f"en: {en_h2}\nzh: {zh_h2}",
        )

    def test_h3_count_same(self) -> None:
        en_h3 = _extract_h3_titles(_read(EN_PATH))
        zh_h3 = _extract_h3_titles(_read(ZH_PATH))
        self.assertEqual(
            len(en_h3),
            len(zh_h3),
            f"troubleshooting H3 count 不一致 (en {len(en_h3)} vs "
            f"zh-CN {len(zh_h3)})\nen: {en_h3}\nzh: {zh_h3}",
        )


# ============================================================
# #2: H2 编号必须与章节表一致（1..N 连续）
# ============================================================
class TestH2NumberingParity(unittest.TestCase):
    EXPECTED_NUMBERS = [num for num, _, _ in SECTION_KEYWORDS]

    def test_en_h2_numbered_sequentially(self) -> None:
        nums = _extract_numbered_h2(_read(EN_PATH))
        self.assertEqual(
            nums,
            self.EXPECTED_NUMBERS,
            f"en docs H2 编号 drift, 期望 {self.EXPECTED_NUMBERS}, "
            f"实际 {nums} — 新增章节请按顺序编号，不要跳号",
        )

    def test_zh_h2_numbered_sequentially(self) -> None:
        nums = _extract_numbered_h2(_read(ZH_PATH))
        self.assertEqual(
            nums,
            self.EXPECTED_NUMBERS,
            f"zh-CN docs H2 编号 drift, 期望 {self.EXPECTED_NUMBERS}, 实际 {nums}",
        )


# ============================================================
# #4: 关键章节存在性（每个编号 H2）
#    每个章节作 subTest 便于失败定位
# ============================================================
class TestNumberedSectionsExist(unittest.TestCase):
    """每个编号章节，双语必须都存在（各按主题关键字检测）"""

    SECTION_KEYWORDS = SECTION_KEYWORDS

    def test_every_numbered_section_exists(self) -> None:
        en = _read(EN_PATH)
        zh = _read(ZH_PATH)
        for num, en_key, zh_key in self.SECTION_KEYWORDS:
            with self.subTest(section=num, language="en"):
                m = re.search(
                    rf"^##\s+{num}\.\s+.*{re.escape(en_key)}",
                    en,
                    re.MULTILINE,
                )
                self.assertIsNotNone(m, f"en docs 缺少 章节 {num} 含 {en_key!r}")
            with self.subTest(section=num, language="zh-CN"):
                m = re.search(
                    rf"^##\s+{num}\.\s+.*{re.escape(zh_key)}",
                    zh,
                    re.MULTILINE,
                )
                self.assertIsNotNone(m, f"zh-CN docs 缺少 章节 {num} 含 {zh_key!r}")


# ============================================================
# #5: 结尾"Still stuck"章节存在
# ============================================================
class TestStillStuckSectionPresent(unittest.TestCase):
    def test_en_has_still_stuck(self) -> None:
        en = _read(EN_PATH)
        m = re.search(r"^##\s+Still stuck", en, re.MULTILINE)
        self.assertIsNotNone(m, "en docs 必须有结尾 ## Still stuck? 章节")

    def test_zh_has_still_stuck(self) -> None:
        zh = _read(ZH_PATH)
        m = re.search(r"^##\s+还是没解决", zh, re.MULTILINE)
        self.assertIsNotNone(m, "zh-CN docs 必须有结尾 ## 还是没解决？ 章节")


# ============================================================
# #6: 文档行数差距不能超过 30%
#    中英行数会有自然差异（中文紧凑 / 标点不同 / 翻译伸缩）
#    但 30% 是经验阈值，>= 30% 通常意味着单语漏更新
# ============================================================
class TestLineCountSanity(unittest.TestCase):
    MAX_LINE_DIFF_RATIO = 0.30

    def test_line_counts_within_30_percent(self) -> None:
        en_lines = len(_read(EN_PATH).splitlines())
        zh_lines = len(_read(ZH_PATH).splitlines())
        max_lines = max(en_lines, zh_lines)
        min_lines = min(en_lines, zh_lines)
        ratio = (max_lines - min_lines) / max_lines
        self.assertLessEqual(
            ratio,
            self.MAX_LINE_DIFF_RATIO,
            f"docs/troubleshooting 双语行数差距 {ratio:.1%} > "
            f"{self.MAX_LINE_DIFF_RATIO:.0%} 阈值 (en {en_lines} 行 vs "
            f"zh {zh_lines} 行) — 单语可能漏更新，检查最近 5 个 commit",
        )


if __name__ == "__main__":
    unittest.main()
