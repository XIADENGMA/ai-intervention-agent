"""ESLint rule ``aiia-i18n/no-missing-i18n-key`` stays wired in the VS Code package.

规则在 ``eslint-plugin-aiia-i18n.mjs``，由 ``eslint.config.mjs`` 启用。本测试：坏 key 必须报错；
真实 key 不报错。用 ``--stdin`` + 虚构 ``--stdin-filename`` 喂源码，不在仓库里落盘；无 ``npx`` 时 SKIP。
"""

from __future__ import annotations

import json
import shlex
import shutil
import subprocess
import tempfile
import unittest
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parent.parent
VSCODE_DIR = REPO_ROOT / "packages" / "vscode"


def _run_via_shell(cmd: str, timeout: int = 60):
    """通过 interactive zsh 执行命令，以加载 fnm 管理的 ``npx`` / ``node``
    shell function（直接 subprocess 看不到，与 ``scripts/ci_gate.py`` 同款）。"""
    shell = shutil.which("zsh") or shutil.which("bash")
    if shell is None:
        return None
    return subprocess.run(
        [shell, "-i", "-c", cmd],
        capture_output=True,
        text=True,
        timeout=timeout,
        check=False,
    )


def _eslint_available() -> bool:
    """通过 interactive shell 探测 npx-eslint（fnm-aware）。"""
    if (VSCODE_DIR / "node_modules" / "eslint").is_dir():
        return True
    proc = _run_via_shell(
        f"cd {VSCODE_DIR!s} && npx --no-install eslint --version",
        timeout=30,
    )
    return proc is not None and proc.returncode == 0 and bool(proc.stdout.strip())


# ESLint 只拿这个名字去匹配 flat config 的 ``files`` 和忽略规则，这个文件并不存在。
_STDIN_FILENAME = "aiia_i18n_fixture.js"


def _run_eslint(js_source: str) -> list[dict]:
    """Run ESLint against ``js_source`` using the real project config.

    源码从系统临时文件经 stdin 喂入，避免在 ``packages/vscode/`` 里写短命文件导致 xdist 竞态。
    """
    with tempfile.NamedTemporaryFile(
        mode="w",
        suffix=".js",
        delete=False,
        encoding="utf-8",
    ) as tmp:
        tmp.write(js_source)
        tmp_path = Path(tmp.name)
    try:
        proc = _run_via_shell(
            f"cd {VSCODE_DIR!s} && npx --no-install eslint --format json "
            f"--stdin --stdin-filename {_STDIN_FILENAME} < {shlex.quote(str(tmp_path))}",
            timeout=90,
        )
        if proc is None:
            raise RuntimeError("no shell available to invoke ESLint")
        if not proc.stdout.strip():
            raise RuntimeError(
                f"no ESLint output (rc={proc.returncode})\nstderr={proc.stderr!r}"
            )
        # Some interactive-shell wrappers prepend banner noise on stderr
        # but stdout holds the pure JSON array. Still, a defensive parse
        # below makes failures obvious.
        return json.loads(proc.stdout)
    finally:
        tmp_path.unlink(missing_ok=True)


@unittest.skipUnless(
    _eslint_available(),
    "npx / eslint not available (run `npm ci` in packages/vscode first)",
)
class TestAiiaI18nEslintRule(unittest.TestCase):
    RULE = "aiia-i18n/no-missing-i18n-key"

    def test_unknown_key_triggers_rule(self) -> None:
        source = (
            "// fixture: deliberately unknown key\n"
            "function test() { t('this.key.does.not.exist.abcxyz') }\n"
        )
        results = _run_eslint(source)
        self.assertEqual(len(results), 1)
        messages = results[0].get("messages", [])
        matching = [m for m in messages if m.get("ruleId") == self.RULE]
        self.assertEqual(
            len(matching),
            1,
            f"Expected 1 {self.RULE!r} error, got {len(matching)}: {messages!r}",
        )
        self.assertIn("this.key.does.not.exist.abcxyz", matching[0].get("message", ""))

    def test_known_key_does_not_trigger_rule(self) -> None:
        # 'status.submitEmpty' exists in both packages/vscode/locales/en.json
        # and static/locales/en.json, so it must pass.
        source = (
            "// fixture: real key (present in both locales)\n"
            "function test() { t('status.submitEmpty') }\n"
        )
        results = _run_eslint(source)
        self.assertEqual(len(results), 1)
        messages = results[0].get("messages", [])
        bad = [m for m in messages if m.get("ruleId") == self.RULE]
        self.assertEqual(
            bad,
            [],
            f"Rule incorrectly fired on a known-good key: {bad!r}",
        )

    def test_rule_ignores_keys_built_at_run_time(self) -> None:
        """A key that is not a plain string literal is not checked."""
        source = "function test(name) { t('this.' + name); t(`this.looks.${name}`) }\n"
        results = _run_eslint(source)
        messages = results[0].get("messages", [])
        bad = [m for m in messages if m.get("ruleId") == self.RULE]
        self.assertEqual(
            bad,
            [],
            f"Rule incorrectly fired on a key built at run time: {bad!r}",
        )

    def test_the_rule_text_names_what_it_skips(self) -> None:
        """The text of the rule says what the two tests above show."""
        text = (VSCODE_DIR / "eslint-plugin-aiia-i18n.mjs").read_text(encoding="utf-8")
        self.assertIn("Member calls such as `obj.t()`", text)
        self.assertIn("keys that are built at run time are not checked", text)

    def test_rule_ignores_member_access(self) -> None:
        """obj.t('...') MUST NOT trip the rule (the text of the rule says so)."""
        source = "function test() { const api = {}; api.t('this.looks.fake') }\n"
        results = _run_eslint(source)
        messages = results[0].get("messages", [])
        bad = [m for m in messages if m.get("ruleId") == self.RULE]
        self.assertEqual(
            bad,
            [],
            f"Rule incorrectly fired on member-access t(): {bad!r}",
        )


if __name__ == "__main__":
    unittest.main()
