"""Pre-commit must keep ``.min.js`` / ``.min.css`` in sync with sources.

``_get_minified_file()`` serves an existing min file with no mtime check, so
stale minified assets break local dev. This test pins the
``check-static-minified-fresh`` hook: it runs ``minify_assets.py --check`` on
``src/.../static/(css|js)/`` at the default pre-commit stage.
"""

from __future__ import annotations

import unittest
from pathlib import Path

import yaml

REPO_ROOT = Path(__file__).resolve().parent.parent
PRECOMMIT_PATH = REPO_ROOT / ".pre-commit-config.yaml"
MINIFY_SCRIPT_PATH = REPO_ROOT / "scripts" / "minify_assets.py"

HOOK_ID = "check-static-minified-fresh"


def _load_precommit() -> dict:
    with PRECOMMIT_PATH.open(encoding="utf-8") as fh:
        return yaml.safe_load(fh)


def _find_hook(config: dict, hook_id: str) -> dict | None:
    for repo in config.get("repos", []):
        for hook in repo.get("hooks", []):
            if hook.get("id") == hook_id:
                return hook
    return None


class TestMinifyCheckHookExists(unittest.TestCase):
    def test_minify_check_hook_present(self) -> None:
        config = _load_precommit()
        hook = _find_hook(config, HOOK_ID)
        self.assertIsNotNone(
            hook,
            msg=(
                f".pre-commit-config.yaml 必须包含 "
                f"id={HOOK_ID!r} hook。编辑 .js/.css 后 Flask "
                "仍可能 serve 旧的 .min.js / .min.css (_get_minified_file() "
                "只判定文件存在，不判定新鲜度)。移除该 hook 会让 "
                "stale .min 资产问题再次发生。"
                "若要移除，须先说明理由并改相关测试。"
            ),
        )

    def test_minify_check_hook_entry_actually_runs_minify_check(self) -> None:
        config = _load_precommit()
        hook = _find_hook(config, HOOK_ID)
        assert hook is not None
        entry = hook.get("entry", "")
        self.assertIn(
            "minify_assets.py",
            entry,
            msg=(
                f"{HOOK_ID!r} hook 的 entry 必须运行 minify_assets.py "
                f"(当前: {entry!r})。改成 'echo skip' 会让 hook 永远 pass "
                "但不执行任何检查。"
            ),
        )
        self.assertIn(
            "--check",
            entry,
            msg=(
                f"{HOOK_ID!r} hook 的 entry 必须带 --check "
                f"(当前: {entry!r})。不带 --check 会写入新的 .min 文件, "
                "把 pre-commit 从校验变成改写, "
                "用户会看到意外的 dirty working tree。"
            ),
        )

    def test_minify_check_hook_filters_css_or_js_files(self) -> None:
        config = _load_precommit()
        hook = _find_hook(config, HOOK_ID)
        assert hook is not None
        files = hook.get("files", "")
        self.assertTrue(
            "css" in files and "js" in files,
            msg=(
                f"{HOOK_ID!r} hook 的 files filter 必须同时"
                f"匹配 .css 和 .js (当前: {files!r})。只匹配其中一个会让"
                "另一边的 stale .min 问题逃逸; "
                ".css 与 .js 两侧都须覆盖。"
            ),
        )

    def test_minify_check_hook_targets_static_directory(self) -> None:
        config = _load_precommit()
        hook = _find_hook(config, HOOK_ID)
        assert hook is not None
        files = hook.get("files", "")
        self.assertIn(
            "static",
            files,
            msg=(
                f"{HOOK_ID!r} hook 的 files filter 必须"
                f"限定 static 目录 (当前: {files!r})。否则 docs/fixtures "
                "里的 .js 改动也会触发，浪费每次 commit 的时间。"
            ),
        )


class TestMinifyCheckHookRunsAtPreCommitStage(unittest.TestCase):
    def test_hook_not_relegated_to_manual_or_pre_push_only(self) -> None:
        config = _load_precommit()
        hook = _find_hook(config, HOOK_ID)
        assert hook is not None
        stages = hook.get("stages")
        if stages is None:
            return
        forbidden_only_stages = {"manual", "pre-push", "post-commit"}
        if set(stages).issubset(forbidden_only_stages):
            self.fail(
                f"{HOOK_ID!r} hook stages = {stages!r}, "
                f"但 minify check 必须在 [pre-commit] 阶段 (default) 跑才能"
                "在 commit 前 fail-closed。只跑在 manual/pre-push/post-commit "
                "会把检测推到 push 之后。"
            )


class TestMinifyScriptStillExists(unittest.TestCase):
    """hook entry 指向脚本，删了脚本会让 hook 在每次 commit 都 OSError。"""

    def test_minify_assets_script_still_exists(self) -> None:
        self.assertTrue(
            MINIFY_SCRIPT_PATH.exists(),
            msg=(
                f"scripts/minify_assets.py 仍必须存在 "
                f"(检查路径: {MINIFY_SCRIPT_PATH}). 该脚本是 hook entry "
                "的目标；删除会让下一次 commit 因 'No such "
                "file' 而失败。替换脚本时须同步更新本测试 + "
                ".pre-commit-config.yaml + web_ui.py 的 _get_minified_file。"
            ),
        )

    def test_minify_assets_script_exposes_check_flag(self) -> None:
        contents = MINIFY_SCRIPT_PATH.read_text(encoding="utf-8")
        self.assertIn(
            "--check",
            contents,
            msg=(
                "scripts/minify_assets.py 必须仍支持 "
                "--check 参数。hook entry 依赖该 flag 做内容比较 "
                "(content_drifts) 而不是 mtime 比较 (在 fresh clone / CI "
                "上 mtime 不可信)。"
            ),
        )


if __name__ == "__main__":
    unittest.main()
