"""``.github/workflows/test.yml`` must not ignore docs or ``*.md`` on CI.

Ignoring ``docs/**`` and ``**/*.md`` let doc-only commits skip pytest
guards on ``CHANGELOG.md``, README, and other markdown sources.
``test.yml`` must still run on those paths. ``LICENSE`` and
``.github/ISSUE_TEMPLATE/**`` may stay ignored.
"""

from __future__ import annotations

import unittest
from pathlib import Path

import yaml

ROOT = Path(__file__).resolve().parents[1]
TEST_YML = ROOT / ".github/workflows/test.yml"

# Globs that must not appear in paths-ignore (would let
# doc-related CHANGELOG / docs / README tests slip through).
FORBIDDEN_GLOBS = ("**/*.md", "docs/**")

# Globs we still expect to be ignored (genuinely outside the test
# surface). If you change these, also update the workflow file +
# this constant.
REQUIRED_GLOBS = (".github/ISSUE_TEMPLATE/**", "LICENSE")


def _load_workflow() -> dict:
    """Parse ``test.yml`` and return the YAML dict.

    PyYAML treats ``on:`` as the Python ``True`` key (Norway-problem-
    style), so we walk both spellings to handle YAML
    spec quirks.
    """
    text = TEST_YML.read_text(encoding="utf-8")
    return yaml.safe_load(text)


def _get_on_block(doc: dict) -> dict:
    """Find the ``on:`` block regardless of YAML's ``true`` casting.

    PyYAML's safe_load treats the bare ``on:`` key as Python ``True``
    (Norway-problem-style); we accept both spellings.
    """
    if "on" in doc:
        block = doc["on"]
    elif True in doc:
        block = doc[True]
    else:
        raise KeyError("test.yml 缺失 on: 块")
    if not isinstance(block, dict):
        raise TypeError(f"test.yml 的 on: 块形态非 dict (got {type(block).__name__})")
    return block


class TestR181WorkflowPathsIgnore(unittest.TestCase):
    """``.github/workflows/test.yml`` paths-ignore 必须排除 docs/md。"""

    def setUp(self) -> None:
        self.assertTrue(TEST_YML.exists(), "test.yml 必须存在")
        self.workflow = _load_workflow()
        self.on_block = _get_on_block(self.workflow)

    def _paths_ignore_for(self, trigger: str) -> list[str]:
        block = self.on_block.get(trigger)
        if not isinstance(block, dict):
            self.fail(f"on.{trigger} 必须是 dict (got {type(block).__name__})")
        # YAML preserves dash-keys; the field name in the workflow
        # is ``paths-ignore`` (literal).
        pi = block.get("paths-ignore")
        if not isinstance(pi, list):
            self.fail(
                f"on.{trigger}.paths-ignore 必须是 list (got {type(pi).__name__})"
            )
        return pi

    def test_push_paths_ignore_excludes_docs(self) -> None:
        pi = self._paths_ignore_for("push")
        for forbidden in FORBIDDEN_GLOBS:
            self.assertNotIn(
                forbidden,
                pi,
                f"on.push.paths-ignore 不能含 {forbidden!r} "
                f"（否则 CHANGELOG/docs 改动会跳过 CI）。"
                f"实际: {pi}",
            )

    def test_pull_request_paths_ignore_excludes_docs(self) -> None:
        pi = self._paths_ignore_for("pull_request")
        for forbidden in FORBIDDEN_GLOBS:
            self.assertNotIn(
                forbidden,
                pi,
                f"on.pull_request.paths-ignore 不能含 {forbidden!r}。实际: {pi}",
            )

    def test_push_paths_ignore_keeps_inert_globs(self) -> None:
        pi = self._paths_ignore_for("push")
        for required in REQUIRED_GLOBS:
            self.assertIn(
                required,
                pi,
                f"on.push.paths-ignore 应保留 {required!r}（无 pytest "
                f"guard 读取这些路径，跑 CI 是浪费）。实际: {pi}",
            )

    def test_pull_request_paths_ignore_keeps_inert_globs(self) -> None:
        pi = self._paths_ignore_for("pull_request")
        for required in REQUIRED_GLOBS:
            self.assertIn(
                required,
                pi,
                f"on.pull_request.paths-ignore 应保留 {required!r}。实际: {pi}",
            )

    def test_workflow_explains_why_docs_are_not_ignored(self) -> None:
        """Inline comment explains the removal so future contributors
        find the history before re-adding ``docs/**``."""
        text = TEST_YML.read_text(encoding="utf-8")
        self.assertRegex(
            text,
            r"paths-ignore[^\n]*\n[^\n]*(CHANGELOG|docs|guard)",
            "test.yml 注释必须解释为何不把 docs/md 放进 paths-ignore",
        )

    def test_codeql_and_vscode_workflows_dont_run_doc_guards(self) -> None:
        """``codeql.yml`` / ``vscode.yml`` must not invoke pytest or ci_gate.

        Those workflows may ignore docs; only ``test.yml`` runs doc guards.
        """
        forbidden_invocations = (
            "pytest",
            "ci_gate.py",
            "test_housekeeping",
            "test_docs_links",
            "test_changelog",
            "test_readme",
            "test_generate_docs",
            "check_i18n",
            "check_locales",
        )
        workflow_dir = ROOT / ".github/workflows"
        for name in ("codeql.yml", "vscode.yml"):
            wf = workflow_dir / name
            self.assertTrue(wf.exists(), f"{name} 必须存在")
            text = wf.read_text(encoding="utf-8")
            for needle in forbidden_invocations:
                self.assertNotIn(
                    needle,
                    text,
                    f".github/workflows/{name} 不应调用 {needle!r}。"
                    "若加入 doc-aware 检查，需要先重审 paths-ignore 策略。",
                )


if __name__ == "__main__":
    unittest.main()
