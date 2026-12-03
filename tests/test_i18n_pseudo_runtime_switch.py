"""pseudo locale 运行时切换：normalize、loadLocale 映射、detectLang 与 VS Code 设置声明。

``normalizeLang('pseudo')`` 不塌陷；``loadLocale`` 读 ``locales/_pseudo/pseudo.json``；
支持 URL 与 localStorage。两份 ``i18n.js`` 同测，无 Node 时跳过。

After the cutover the Python product and the page scripts are gone. This file keeps the tests that read files that stay: the VS Code panel, the stylesheets, the locales and the guides.
"""

from __future__ import annotations

import json
import shutil
import subprocess
import textwrap
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
VSCODE_I18N = ROOT / "packages" / "vscode" / "i18n.js"
VSCODE_PACKAGE_JSON = ROOT / "packages" / "vscode" / "package.json"


def _node_available() -> bool:
    return shutil.which("node") is not None


_NODE_MESSAGE = "node runtime unavailable"


def _eval(js: str) -> str:
    proc = subprocess.run(
        ["node", "-e", js],
        capture_output=True,
        text=True,
        timeout=15,
        check=False,
    )
    if proc.returncode != 0:
        raise RuntimeError(
            f"node exited {proc.returncode}:\nstdout={proc.stdout!r}\nstderr={proc.stderr!r}"
        )
    return proc.stdout


def _harness(i18n_path: Path, body: str, *, with_location: str | None = None) -> str:
    """Load ``i18n.js`` under a simulated browser globals object and
    execute ``body``. Optionally inject a ``window.location`` stub so we
    can test the URL-based pseudo toggle."""
    # Node 21+ 把 ``globalThis.navigator`` 变成只读 accessor property（getter-only），
    # 直接 ``globalThis.navigator = ...`` 会被静默忽略，导致 mock 失效后 detectLang
    # 仍然读到运行环境真实的 ``navigator.language``（例如 ``'en-US'``）。统一用
    # ``Object.defineProperty`` 把它重写为可写 data property，让单测里的 mock 不会
    # 因为 Node 版本升级而失效。
    header = textwrap.dedent(
        """
        globalThis.window = globalThis;
        globalThis.document = undefined;
        Object.defineProperty(globalThis, 'navigator', { value: { language: 'en' }, writable: true, configurable: true, enumerable: true });
        globalThis.localStorage = {
          _m: Object.create(null),
          getItem(k) { return this._m[k] || null; },
          setItem(k, v) { this._m[k] = String(v); },
          removeItem(k) { delete this._m[k]; },
        };
        %(location_stub)s
        require(%(path_literal)s);
        const api = globalThis.AIIA_I18N;
        """
    ) % {
        "path_literal": json.dumps(str(i18n_path)),
        "location_stub": (
            (
                "globalThis.window.location = { search: "
                + json.dumps(with_location)
                + " };"
            )
            if with_location is not None
            else ""
        ),
    }
    return _eval(header + "\n" + body)


@unittest.skipUnless(_node_available(), _NODE_MESSAGE)
class TestPseudoNormalizeLang(unittest.TestCase):
    """``normalizeLang`` must preserve the pseudo tag exactly."""

    def _assert_roundtrip(self, i18n_path: Path) -> None:
        for raw in ("pseudo", "PSEUDO", "xx-AC", "xx", "  pseudo  "):
            out = _harness(
                i18n_path,
                f"process.stdout.write(api.normalizeLang({json.dumps(raw)}));",
            )
            self.assertEqual(out, "pseudo", f"{i18n_path.name}: {raw!r} → {out!r}")

    def test_vscode_preserves_pseudo(self) -> None:
        self._assert_roundtrip(VSCODE_I18N)


class TestPseudoVscodeSetting(unittest.TestCase):
    """VS Code package.json must declare the pseudo-locale setting so
    ``settings.json`` discovery works in the Command Palette."""

    def test_setting_declared(self) -> None:
        pkg = json.loads(VSCODE_PACKAGE_JSON.read_text(encoding="utf-8"))
        props = (
            pkg.get("contributes", {}).get("configuration", {}).get("properties", {})
        )
        self.assertIn("ai-intervention-agent.i18n.pseudoLocale", props)
        spec = props["ai-intervention-agent.i18n.pseudoLocale"]
        self.assertEqual(spec.get("type"), "boolean")
        self.assertEqual(spec.get("default"), False)
        # Experimental tag keeps VS Code from surfacing it as a
        # "suggested" setting in the default Settings view.
        self.assertIn("experimental", spec.get("tags", []))


if __name__ == "__main__":
    unittest.main()
