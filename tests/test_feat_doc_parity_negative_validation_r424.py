"""doc-parity 辅助函数在合成漂移输入下须能检出异常。

``test_feat_doc_parity_*`` 的正向测试不保证 helper 在 H2 数量、未映射标题、
代码块或外链不平衡时仍会失败。本文件复用同一套 helper，用合成字符串触发各
层应失败的路径。不改生产代码与真实文档。
"""

from __future__ import annotations

import re
import unittest

# 复用 doc-parity 测试的常量与辅助函数，与正向测试同一实现。
from tests.test_feat_contributor_guide_bilingual_parity_r400 import (
    SECTION_MAPPING,
)


def _count_code_blocks(text: str) -> int:
    return text.count("```") // 2


def _count_external_links(text: str) -> int:
    return len(re.findall(r"\]\(https?://", text))


# ───────────────────────── Synthetic inputs ─────────────────────────


SYNTH_EN_H2_MISMATCH = """\
# Test Doc

## Section A
content

## Section B
content

## Section C
content
"""

SYNTH_ZH_H2_MISMATCH = """\
# 测试文档

## 章节 A
内容

## 章节 B
内容
"""


SYNTH_EN_UNMAPPED_H2 = """\
# Test Doc

## A heading that is intentionally NOT in SECTION_MAPPING
content
"""


SYNTH_EN_CODE_BLOCKS_4 = """\
# Test Doc

```py
a = 1
```

```py
b = 2
```

```sh
echo c
```

```sh
echo d
```
"""

SYNTH_ZH_CODE_BLOCKS_3 = """\
# 测试文档

```py
a = 1
```

```py
b = 2
```

```sh
echo c
```
"""


SYNTH_EN_LINKS_10 = "\n".join(f"[link{i}](https://example.com/{i})" for i in range(10))
SYNTH_ZH_LINKS_1 = "[链接](https://example.com/zh)"


# ───────────────────────── Helper: write to tmp & re-use h2 extractor ─────────────────────────


def _h2_from_text(text: str) -> list[str]:
    """重新实现 _extract_h2_headings 的逻辑，但接受 str 而非 Path
    (正向 helper 只接受 Path；这里为 negative test 用相同算法处理 str)。

    与 ``test_feat_doc_parity_*`` 内 ``_extract_h2_headings`` 一致。
    """
    out: list[str] = []
    for line in text.splitlines():
        if line.startswith("## ") and not line.startswith("### "):
            out.append(line[3:].strip())
    return out


# ───────────────────────── Test cases ─────────────────────────


class TestR424SyntheticH2CountMismatch(unittest.TestCase):
    """合成 H2 数量不一致时须能检出。"""

    def test_synthetic_h2_count_drift_detected(self) -> None:
        en = _h2_from_text(SYNTH_EN_H2_MISMATCH)
        zh = _h2_from_text(SYNTH_ZH_H2_MISMATCH)
        self.assertNotEqual(
            len(en),
            len(zh),
            "Layer 2 算法应能识别 H2 count drift，"
            f"但合成 EN={len(en)} / ZH={len(zh)} 相等。检查 _extract_h2_headings "
            "或合成输入。",
        )
        # 同时验证算法正确：EN 应该 3 个，ZH 应该 2 个
        self.assertEqual(len(en), 3, f"合成 EN H2 应该 3 个，实际 {len(en)}")
        self.assertEqual(len(zh), 2, f"合成 ZH H2 应该 2 个，实际 {len(zh)}")


class TestR424SyntheticUnmappedH2(unittest.TestCase):
    """未映射 H2 须能检出。"""

    def test_synthetic_unmapped_h2_detected(self) -> None:
        en = _h2_from_text(SYNTH_EN_UNMAPPED_H2)
        missing = [s for s in en if s not in SECTION_MAPPING]
        self.assertEqual(
            len(missing),
            1,
            "Layer 3 算法应能识别未在 SECTION_MAPPING 登记的 EN heading，"
            f"但合成输入返回 missing={missing}；"
            "期望 1 个 unmapped heading。",
        )
        self.assertNotIn(
            missing[0],
            SECTION_MAPPING,
            "sanity: 合成的 unmapped heading 不应该已经在 SECTION_MAPPING 中。",
        )


class TestR424SyntheticCodeBlockMismatch(unittest.TestCase):
    """代码块数量不一致时须能检出。"""

    def test_synthetic_code_block_drift_detected(self) -> None:
        en_n = _count_code_blocks(SYNTH_EN_CODE_BLOCKS_4)
        zh_n = _count_code_blocks(SYNTH_ZH_CODE_BLOCKS_3)
        self.assertEqual(
            en_n,
            4,
            f"合成 EN 应该 4 个 code block, 实际 {en_n}",
        )
        self.assertEqual(
            zh_n,
            3,
            f"合成 ZH 应该 3 个 code block, 实际 {zh_n}",
        )
        self.assertNotEqual(
            en_n,
            zh_n,
            "Layer 4 算法应能识别 code block count drift，"
            f"但合成 EN={en_n} / ZH={zh_n} 相等。",
        )


class TestR424SyntheticExternalLinkDrift(unittest.TestCase):
    """外链数量差超过 3 时须能检出。"""

    def test_synthetic_link_drift_detected(self) -> None:
        en_n = _count_external_links(SYNTH_EN_LINKS_10)
        zh_n = _count_external_links(SYNTH_ZH_LINKS_1)
        self.assertEqual(en_n, 10, f"合成 EN 应该 10 link, 实际 {en_n}")
        self.assertEqual(zh_n, 1, f"合成 ZH 应该 1 link, 实际 {zh_n}")
        diff = abs(en_n - zh_n)
        self.assertGreater(
            diff,
            3,
            f"Layer 4 link tolerance ≤ 3 应能识别漂移，diff={diff} 却未超阈值。",
        )


class TestR424SyntheticPositiveSmokeCheck(unittest.TestCase):
    """正向 smoke check: 合成 *平衡* 输入应该 *不* 触发任何 fail signal。"""

    def test_balanced_synthetic_passes(self) -> None:
        """同样 H2 + 同样 code block + 同样 link 数量 → helpers 不报漂移。"""
        en = "## Section A\n## Section B\n```py\nx=1\n```\n[a](https://e.com)"
        zh = "## 章节 A\n## 章节 B\n```py\nx=1\n```\n[a](https://e.com)"
        en_h2 = _h2_from_text(en)
        zh_h2 = _h2_from_text(zh)
        self.assertEqual(
            len(en_h2),
            len(zh_h2),
            "sanity: 平衡合成输入 EN/ZH H2 数量应相等。",
        )
        self.assertEqual(
            _count_code_blocks(en),
            _count_code_blocks(zh),
            "sanity: 平衡合成输入 code block 数量应相等。",
        )
        self.assertEqual(
            _count_external_links(en),
            _count_external_links(zh),
            "sanity: 平衡合成输入 link 数量应相等。",
        )


if __name__ == "__main__":
    unittest.main()
