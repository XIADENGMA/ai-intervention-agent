"""``ty check`` stays in ``.pre-commit-config.yaml`` and in the ``tools`` job of ``test.yml``.

A release once failed in CI because ``ty`` ran only there, not locally.
Guards: hook id ``ty-check`` runs ``ty check`` on ``.py`` at pre-commit
stage; CI still runs ``ty`` as the authority.
"""

from __future__ import annotations

import unittest
from pathlib import Path

import yaml

REPO_ROOT = Path(__file__).resolve().parent.parent
PRECOMMIT_PATH = REPO_ROOT / ".pre-commit-config.yaml"
TEST_WORKFLOW_PATH = REPO_ROOT / ".github" / "workflows" / "test.yml"
MAKEFILE_PATH = REPO_ROOT / "Makefile"


def _load_precommit() -> dict:
    with PRECOMMIT_PATH.open(encoding="utf-8") as fh:
        return yaml.safe_load(fh)


def _find_hook(config: dict, hook_id: str) -> dict | None:
    for repo in config.get("repos", []):
        for hook in repo.get("hooks", []):
            if hook.get("id") == hook_id:
                return hook
    return None


class TestTyCheckHookExists(unittest.TestCase):
    def test_ty_check_hook_present_in_precommit_config(self) -> None:
        config = _load_precommit()
        hook = _find_hook(config, "ty-check")
        self.assertIsNotNone(
            hook,
            msg=(
                ".pre-commit-config.yaml 必须包含 id='ty-check' hook。"
                "ty 须在 commit 前本地运行，防止 v1.7.5-style release 失败 "
                "(本地不跑 ty, 推到 CI 才发现, 已经太晚)。如果你想移除这个 hook, "
                "必须先在 ai-intervention-agent 工具里说明理由 "
                "(ty check ~1s 不该是 'slow hook')。"
            ),
        )

    def test_ty_check_hook_entry_actually_runs_ty(self) -> None:
        config = _load_precommit()
        hook = _find_hook(config, "ty-check")
        assert hook is not None
        entry = hook.get("entry", "")
        self.assertIn(
            "ty check",
            entry,
            msg=(
                f"ty-check hook 的 entry 必须真正运行 ``ty check`` "
                f"(当前: {entry!r})。被静默改成 no-op (e.g. 'echo skip') 会让 "
                "v1.7.5-style 失败再次发生且更隐蔽 (CI 通过 + 本地 hook 通过, "
                "但实际什么都没检查)。"
            ),
        )

    def test_ty_check_hook_filters_python_files(self) -> None:
        config = _load_precommit()
        hook = _find_hook(config, "ty-check")
        assert hook is not None
        files = hook.get("files", "")
        self.assertIn(
            ".py",
            files,
            msg=(
                f"ty-check hook 的 files filter 必须匹配 .py "
                f"(当前: {files!r}). 如果改成 .md 之类，hook 永远不会被任何 "
                "Python 改动触发，等于失效。"
            ),
        )


class TestTyCheckHookRunsAtPreCommitStage(unittest.TestCase):
    def test_ty_check_hook_runs_at_default_or_pre_commit_stage(self) -> None:
        config = _load_precommit()
        hook = _find_hook(config, "ty-check")
        assert hook is not None
        stages = hook.get("stages")
        if stages is None:
            return
        forbidden_only_stages = {"manual", "pre-push", "post-commit"}
        if set(stages).issubset(forbidden_only_stages):
            self.fail(
                f"ty-check hook stages = {stages!r}, 但 ty 必须"
                f"在 [pre-commit] 阶段 (default) 跑才能在 commit 前 fail-closed。"
                "只跑在 manual/pre-push/post-commit 等于把 ty 推回到 push 之后, "
                "无法在 commit 前拦住类型错误。"
            )


class TestCiStillRunsTy(unittest.TestCase):
    """pre-commit 是 fast shadow, CI 仍是 source of truth。两个都要在。"""

    def test_the_tools_job_still_invokes_ty(self) -> None:
        doc = yaml.safe_load(TEST_WORKFLOW_PATH.read_text(encoding="utf-8"))
        commands = [
            line.strip()
            for step in doc["jobs"]["tools"]["steps"]
            for line in str(step.get("run", "")).splitlines()
        ]
        self.assertIn(
            "uv run ty check .",
            commands,
            msg=(
                ".github/workflows/test.yml 的 tools 作业仍必须包含 ty check 调用。"
                "把 ty 从 CI 移除 (即使加了 pre-commit) 会让漏装 hook 的开发者"
                "或 ``--no-verify`` push 路径直接绕过类型检查。"
                "pre-commit 是开发者速度优化，CI 是契约。两者并行。"
            ),
        )

    def test_make_ci_runs_the_same_command(self) -> None:
        contents = MAKEFILE_PATH.read_text(encoding="utf-8")
        self.assertIn("\tuv run --frozen ty check .\n", contents)


if __name__ == "__main__":
    unittest.main()
