"""``docs/architecture{,.zh-CN}.md`` 组件图 Mermaid 与双语内容契约。

检查：H2（Architecture overview / 架构总览）；``graph LR`` 与 Clients/Backend/External
三个 subgraph；Client/Backend/External 节点命名中英一致；文中引用
``test_feat_sse_cross_language_schema_r297`` 与 ``test_feat_perf_baseline_const_r296``。
"""

from __future__ import annotations

import re
import unittest
from pathlib import Path

PROJECT_ROOT = Path(__file__).resolve().parent.parent
# README 结构重构（学顶级仓库精简首页）后，Architecture overview 的
# mermaid component diagram 整体迁移到 docs/architecture{,.zh-CN}.md；
# 本守卫跟随迁移，锁定的图形内容契约不变。
README_EN = PROJECT_ROOT / "docs" / "architecture.md"
README_ZH = PROJECT_ROOT / "docs" / "architecture.zh-CN.md"


def _read(p: Path) -> str:
    return p.read_text(encoding="utf-8")


# ============================================================
# #1: 双语 H2 标题存在
# ============================================================
class TestH2HeadingsPresent(unittest.TestCase):
    def test_en_has_architecture_overview_h2(self) -> None:
        content = _read(README_EN)
        m = re.search(r"^##\s+Architecture overview\s*$", content, re.MULTILINE)
        self.assertIsNotNone(
            m,
            "README.md 必须有 H2 '## Architecture overview'",
        )

    def test_zh_has_architecture_overview_h2(self) -> None:
        content = _read(README_ZH)
        m = re.search(r"^##\s+架构总览\s*$", content, re.MULTILINE)
        self.assertIsNotNone(
            m,
            "README.zh-CN.md 必须有 H2 '## 架构总览'",
        )


# ============================================================
# #2: 章节位置 (Architecture overview 在 Agent / Glass 之前，先总览后
# workflow 的递进 narrative；README 时代的 Key features 锚点已随迁移移除)
# ============================================================
class TestSectionPosition(unittest.TestCase):
    def test_en_position_before_agent_glass(self) -> None:
        content = _read(README_EN)
        m_arch = re.search(r"^##\s+Architecture overview\s*$", content, re.MULTILINE)
        m_agent = re.search(
            r"^##\s+Agent / Glass mode workflow\s*$", content, re.MULTILINE
        )
        self.assertIsNotNone(
            m_arch, "docs/architecture.md 必须有 Architecture overview 章节"
        )
        self.assertIsNotNone(
            m_agent,
            "docs/architecture.md 必须有 Agent / Glass mode workflow 章节作位置锚点",
        )
        assert m_arch and m_agent
        self.assertLess(
            m_arch.start(),
            m_agent.start(),
            "Architecture overview 必须在 Agent / Glass mode workflow 之前",
        )

    def test_zh_position_before_agent_glass(self) -> None:
        content = _read(README_ZH)
        m_arch = re.search(r"^##\s+架构总览\s*$", content, re.MULTILINE)
        m_agent = re.search(
            r"^##\s+Agent / Glass 模式工作流\s*$", content, re.MULTILINE
        )
        self.assertIsNotNone(m_arch, "docs/architecture.zh-CN.md 必须有 架构总览 章节")
        self.assertIsNotNone(
            m_agent,
            "docs/architecture.zh-CN.md 必须有 Agent / Glass 模式工作流 章节作位置锚点",
        )
        assert m_arch and m_agent
        self.assertLess(
            m_arch.start(),
            m_agent.start(),
            "架构总览必须在 Agent / Glass 模式工作流 之前",
        )


# ============================================================
# #3: Mermaid graph LR 存在
# ============================================================
class TestMermaidGraphPresent(unittest.TestCase):
    def test_en_has_mermaid_graph_lr(self) -> None:
        content = _read(README_EN)
        m_arch_start = re.search(
            r"^##\s+Architecture overview\s*$", content, re.MULTILINE
        )
        m_agent = re.search(
            r"^##\s+Agent / Glass mode workflow\s*$", content, re.MULTILINE
        )
        assert m_arch_start and m_agent
        section = content[m_arch_start.end() : m_agent.start()]
        self.assertRegex(
            section,
            r"```mermaid[\s\S]+?graph LR",
            "README.md Architecture overview 必须包含 mermaid graph LR (component diagram)",
        )

    def test_zh_has_mermaid_graph_lr(self) -> None:
        content = _read(README_ZH)
        m_arch_start = re.search(r"^##\s+架构总览\s*$", content, re.MULTILINE)
        m_agent = re.search(
            r"^##\s+Agent / Glass 模式工作流\s*$", content, re.MULTILINE
        )
        assert m_arch_start and m_agent
        section = content[m_arch_start.end() : m_agent.start()]
        self.assertRegex(
            section,
            r"```mermaid[\s\S]+?graph LR",
            "README.zh-CN.md 架构总览必须包含 mermaid graph LR (component diagram)",
        )


# ============================================================
# #4: 3 个 subgraph (Clients / Backend / External)
# ============================================================
class TestThreeSubgraphsPresent(unittest.TestCase):
    def test_en_subgraphs(self) -> None:
        content = _read(README_EN)
        for keyword in (
            'Clients["Clients',
            'Backend["AIIA backend',
            'External["External',
        ):
            self.assertIn(
                keyword,
                content,
                f"README.md Architecture overview 必须有 subgraph {keyword!r}",
            )

    def test_zh_subgraphs(self) -> None:
        content = _read(README_ZH)
        for keyword in ('Clients["客户端', 'Backend["AIIA 后端', 'External["外部'):
            self.assertIn(
                keyword,
                content,
                f"README.zh-CN.md 架构总览必须有 subgraph {keyword!r}",
            )


# ============================================================
# #5-7: 节点命名 parity
# ============================================================
class TestNodeNamingParity(unittest.TestCase):
    CLIENT_LABELS_COMMON = ["LLM Agent", "VS Code", "CLI"]
    BACKEND_LABELS_COMMON = [
        "MCP server",
        "Flask web server",
        "Task queue",
        "Notification manager",
        "Config manager",
    ]
    EXTERNAL_LABELS_COMMON = ["Bark API"]

    def test_en_client_nodes(self) -> None:
        content = _read(README_EN)
        for label in [*self.CLIENT_LABELS_COMMON, "Web browser"]:
            self.assertIn(
                label,
                content,
                f"README.md Architecture overview 必须列出 Client 节点 {label!r}",
            )

    def test_zh_client_nodes(self) -> None:
        content = _read(README_ZH)
        for label in [*self.CLIENT_LABELS_COMMON, "Web 浏览器"]:
            self.assertIn(
                label,
                content,
                f"README.zh-CN.md 架构总览必须列出 Client 节点 {label!r}",
            )

    def test_en_backend_nodes(self) -> None:
        content = _read(README_EN)
        for label in self.BACKEND_LABELS_COMMON:
            self.assertIn(
                label,
                content,
                f"README.md Architecture overview 必须列出 Backend 节点 {label!r}",
            )

    def test_zh_backend_nodes(self) -> None:
        content = _read(README_ZH)
        for label in self.BACKEND_LABELS_COMMON:
            self.assertIn(
                label,
                content,
                f"README.zh-CN.md 架构总览必须列出 Backend 节点 {label!r}",
            )

    def test_en_external_nodes(self) -> None:
        content = _read(README_EN)
        for label in [
            *self.EXTERNAL_LABELS_COMMON,
            "File system",
            "OS<br/>system notifications",
        ]:
            self.assertIn(
                label,
                content,
                f"README.md Architecture overview 必须列出 External 节点 {label!r}",
            )

    def test_zh_external_nodes(self) -> None:
        content = _read(README_ZH)
        for label in [*self.EXTERNAL_LABELS_COMMON, "文件系统", "OS<br/>系统通知"]:
            self.assertIn(
                label,
                content,
                f"README.zh-CN.md 架构总览必须列出 External 节点 {label!r}",
            )


# Invariant test file references in architecture docs
class TestKeyInvariantsReferencesTests(unittest.TestCase):
    def test_en_names_the_two_linked_tests(self) -> None:
        content = _read(README_EN)
        for test_fname in [
            "test_feat_sse_cross_language_schema_r297",
            "test_feat_perf_baseline_const_r296",
        ]:
            self.assertIn(
                test_fname,
                content,
                f"README.md Architecture overview 必须 reference test {test_fname!r} "
                f"以让 reader 知道有 invariant 保护",
            )

    def test_zh_names_the_two_linked_tests(self) -> None:
        content = _read(README_ZH)
        for test_fname in [
            "test_feat_sse_cross_language_schema_r297",
            "test_feat_perf_baseline_const_r296",
        ]:
            self.assertIn(
                test_fname,
                content,
                f"README.zh-CN.md 架构总览必须 reference test {test_fname!r} "
                f"以让 reader 知道有 invariant 保护",
            )


if __name__ == "__main__":
    unittest.main()
