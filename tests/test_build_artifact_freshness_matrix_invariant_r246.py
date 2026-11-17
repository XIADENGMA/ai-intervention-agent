"""Build-artifact freshness: pre-commit hooks run each generator with ``--check``.

Precompress and minify were already on pre-commit; this file locks the rest
(``gen_i18n_types``, ``gen_pseudo_locale``, ``generate_docs`` en/zh-CN, ``generate_pwa_icons``)
so stale artifacts fail at commit time, not only in CI.

| Producer           | Output                                      |
| ------------------ | ------------------------------------------- |
| precompress_static | ``static/**/*.{br,gz}``                     |
| minify_assets      | ``static/**/*.min.{js,css}``                |
| gen_i18n_types     | ``packages/vscode/i18n-keys.d.ts``          |
| gen_pseudo_locale  | ``**/locales/_pseudo/pseudo.json``          |
| generate_docs      | ``docs/api/*.md``, ``docs/api.zh-CN/*.md``  |
| generate_pwa_icons | ``src/ai_intervention_agent/icons/*.{png,ico}`` |

Checks: hook ids exist, each runs ``--check``, ``files`` filters match source domains,
default pre-commit stage, scripts still support ``--check``, and ``ci_gate.py`` still
invokes the same generators (pre-commit alone must not be bypassable with ``--no-verify``).
"""

from __future__ import annotations

import unittest
from pathlib import Path

import yaml

REPO_ROOT = Path(__file__).resolve().parent.parent
PRECOMMIT_PATH = REPO_ROOT / ".pre-commit-config.yaml"
CI_GATE_PATH = REPO_ROOT / "scripts" / "ci_gate.py"

FRESHNESS_HOOKS = {
    "check-i18n-types-fresh": {
        "script": "scripts/gen_i18n_types.py",
        "files_keywords": ("packages/vscode/locales", "en"),
    },
    "check-pseudo-locale-fresh": {
        "script": "scripts/gen_pseudo_locale.py",
        "files_keywords": ("locales", "json"),
    },
    "check-generated-docs-en-fresh": {
        "script": "scripts/generate_docs.py",
        "files_keywords": ("ai_intervention_agent", "py"),
        "extra_entry_tokens": ("--lang", "en"),
    },
    "check-generated-docs-zh-fresh": {
        "script": "scripts/generate_docs.py",
        "files_keywords": ("ai_intervention_agent", "py"),
        "extra_entry_tokens": ("--lang", "zh-CN"),
    },
    "check-pwa-icons-fresh": {
        "script": "scripts/generate_pwa_icons.py",
        "files_keywords": ("ai_intervention_agent/icons", "generate_pwa_icons"),
    },
}


def _load_precommit() -> dict:
    with PRECOMMIT_PATH.open(encoding="utf-8") as fh:
        return yaml.safe_load(fh)


def _find_hook(config: dict, hook_id: str) -> dict | None:
    for repo in config.get("repos", []):
        for hook in repo.get("hooks", []):
            if hook.get("id") == hook_id:
                return hook
    return None


class TestAllHooksPresent(unittest.TestCase):
    def test_all_five_hooks_present_in_precommit(self) -> None:
        config = _load_precommit()
        missing = [hid for hid in FRESHNESS_HOOKS if _find_hook(config, hid) is None]
        self.assertEqual(
            missing,
            [],
            f".pre-commit-config.yaml 必须包含全部 5 个 build-artifact freshness"
            f" hook（与其余 freshness hook 共 7 个构成完整矩阵）。缺失: {missing}."
            f" 如果想移除任何一个 hook, 必须先通过 ai-intervention-agent 问业主,"
            f" 否则会重新打开 stale-build silent-drift 问题。",
        )


class TestEachHookEntryRunsCheck(unittest.TestCase):
    def test_each_hook_entry_invokes_correct_script_with_check(self) -> None:
        config = _load_precommit()
        problems: list[str] = []
        for hook_id, meta in FRESHNESS_HOOKS.items():
            hook = _find_hook(config, hook_id)
            if hook is None:
                continue
            entry = hook.get("entry", "")
            if meta["script"] not in entry:
                problems.append(f"  - {hook_id}: entry={entry!r} 不调 {meta['script']}")
            if "--check" not in entry:
                problems.append(
                    f"  - {hook_id}: entry={entry!r} 缺 --check (会写文件而非"
                    "检查; pre-commit hook 必须 read-only)"
                )
            for token in meta.get("extra_entry_tokens", ()):
                if token not in entry:
                    problems.append(
                        f"  - {hook_id}: entry={entry!r} 缺 token {token!r}"
                    )
        self.assertEqual(
            problems,
            [],
            "部分 hook entry 不正确:\n" + "\n".join(problems),
        )


class TestEachHookFilesFilterIsScoped(unittest.TestCase):
    """避免 hook 在不相关改动上跑（性能 + 噪音）。"""

    def test_each_hook_has_a_scoped_files_filter(self) -> None:
        config = _load_precommit()
        problems: list[str] = []
        for hook_id, meta in FRESHNESS_HOOKS.items():
            hook = _find_hook(config, hook_id)
            if hook is None:
                continue
            files = hook.get("files", "")
            if not files:
                problems.append(
                    f"  - {hook_id}: files filter 为空 — 会在每次 commit 都跑"
                    f"造成性能浪费。请指定 source 文件正则。"
                )
                continue
            for keyword in meta["files_keywords"]:
                if keyword not in files:
                    problems.append(
                        f"  - {hook_id}: files={files!r} 缺关键词 {keyword!r}"
                    )
        self.assertEqual(
            problems,
            [],
            "部分 hook 的 files filter 缺失或失焦:\n" + "\n".join(problems),
        )


class TestNoHookRelegatedToManualOrPrePush(unittest.TestCase):
    def test_all_hooks_run_at_default_or_pre_commit_stage(self) -> None:
        config = _load_precommit()
        problems: list[str] = []
        forbidden = {"manual", "pre-push", "post-commit"}
        for hook_id in FRESHNESS_HOOKS:
            hook = _find_hook(config, hook_id)
            if hook is None:
                continue
            stages = hook.get("stages")
            if stages is None:
                continue
            if set(stages).issubset(forbidden):
                problems.append(
                    f"  - {hook_id}: stages={stages!r} 全部 forbidden ("
                    f"该 hook 必须跑在默认 pre-commit 阶段才能 fail-closed)"
                )
        self.assertEqual(problems, [], "\n".join(problems))


class TestCompanionScriptsStillExist(unittest.TestCase):
    """各 generator 脚本必须存在且仍支持 ``--check``。"""

    def test_all_scripts_exist(self) -> None:
        missing = []
        for hook_id, meta in FRESHNESS_HOOKS.items():
            script_relpath = str(meta["script"])
            script_path = REPO_ROOT / script_relpath
            if not script_path.exists():
                missing.append(f"  - {hook_id}: {script_relpath} 不存在")
        self.assertEqual(
            missing,
            [],
            "hook entry 指向的 script 必须存在 (删除 script "
            "会让每个开发者下一次 commit 都因 OSError 失败):\n" + "\n".join(missing),
        )

    def test_all_scripts_expose_check_flag(self) -> None:
        missing = []
        for hook_id, meta in FRESHNESS_HOOKS.items():
            script_relpath = str(meta["script"])
            script_path = REPO_ROOT / script_relpath
            if not script_path.exists():
                continue
            content = script_path.read_text(encoding="utf-8")
            if "--check" not in content:
                missing.append(f"  - {hook_id}: {script_relpath} 不再支持 --check flag")
        self.assertEqual(
            missing,
            [],
            "所有 hook 关联的脚本必须仍支持 --check (删除"
            "--check 等于让 hook entry 在 argparse 阶段就 fail):\n"
            + "\n".join(missing),
        )


class TestCiGateStillRunsAllChecks(unittest.TestCase):
    """pre-commit 是 fast shadow, CI 仍是 source of truth。"""

    def test_ci_gate_still_invokes_all_generators(self) -> None:
        ci_content = CI_GATE_PATH.read_text(encoding="utf-8")
        unique_scripts = {meta["script"] for meta in FRESHNESS_HOOKS.values()}
        # generate_pwa_icons 仅 pre-commit 守护；其余 generator 仍须在 ci_gate.py 出现。
        required_in_ci = unique_scripts - {"scripts/generate_pwa_icons.py"}
        missing_in_ci: list[str] = []
        for script_relpath in required_in_ci:
            script_name = Path(str(script_relpath)).name
            if script_name not in ci_content:
                missing_in_ci.append(script_name)
        self.assertEqual(
            missing_in_ci,
            [],
            "scripts/ci_gate.py 仍必须调用 gen_i18n_types / "
            "gen_pseudo_locale / generate_docs（pre-commit hook 之外的安全网,"
            " 防止 --no-verify 路径绕过）。缺失："
            f"{missing_in_ci}",
        )


if __name__ == "__main__":
    unittest.main()
