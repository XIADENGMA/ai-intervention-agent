"""Web UI JS（``static/js/*``）不得含硬编码 CJK 字面量。用户可见文案须在
``static/locales/*.json`` 中并通过 ``t('...')`` 渲染。

``scripts/check_i18n_js_no_cjk.py`` 在 CI/pre-commit 拦截；本 pytest 在本地给出行号。
VS Code webview 尚未纳入（legacy CJK 另案迁移）。

同行 ``// aiia:i18n-allow-cjk`` 可豁免刻意保留的中文（慎用）。
"""

from __future__ import annotations

import importlib.util
import sys
import unittest
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parent.parent
SCRIPT_PATH = REPO_ROOT / "scripts" / "check_i18n_js_no_cjk.py"


def _load_gate_module():
    """按模块加载 ``scripts/check_i18n_js_no_cjk.py``（scripts/ 默认不在 sys.path）。"""
    spec = importlib.util.spec_from_file_location(
        "_aiia_check_i18n_js_no_cjk", SCRIPT_PATH
    )
    assert spec is not None and spec.loader is not None
    module = importlib.util.module_from_spec(spec)
    sys.modules[spec.name] = module
    spec.loader.exec_module(module)
    return module


class TestWebUiJsHasNoHardcodedCjk(unittest.TestCase):
    """``static/js/`` 下任何文件都不得含 CJK 字符串字面量。"""

    def test_webui_js_is_cjk_free(self) -> None:
        gate = _load_gate_module()
        violations = gate.collect_violations("webui")
        if violations:
            formatted = "\n".join(
                f"  {path.relative_to(REPO_ROOT).as_posix()}:{line}: {literal!r}"
                for path, line, literal in violations
            )
            self.fail(
                f"Found {len(violations)} hardcoded CJK string literal(s) "
                f"in Web UI JS sources:\n{formatted}\n"
                f"Move user-visible text to static/locales/*.json and "
                f"render via t('...'), or tag the line with "
                f"'// aiia:i18n-allow-cjk' if the literal is deliberately "
                f"hardcoded (e.g. AI prompt defaults)."
            )


if __name__ == "__main__":
    unittest.main()
