#!/usr/bin/env python3
"""CI 门禁：禁止 VS Code 扩展宿主 TypeScript 源文件里出现硬编码 CJK 字面量。

``packages/vscode`` 里的 ``.ts`` 在 Node 扩展宿主运行。用户可见文本与 ``Logger`` 诊断
应走 ``vscode.l10n.t(...)`` → ``l10n/bundle.l10n.*.json``。与
``check_i18n_js_no_cjk.py`` 互补：它默认扫 Web UI 的 ``.js``，加 ``--scope vscode`` 或
``--scope all`` 才扫 ``packages/vscode`` 里的 ``.js``。

扫描 ``packages/vscode`` 下 ``*.ts``，跳过 ``dist/``、``node_modules/``、``out/``、
``.vscode-test/``、``vendor/``、``mathjax/``、``packages/vscode/test/*``。
字面量由 ``scripts/js_source_scan.py`` 识别；``\\u`` / ``\\x`` 转义会先还原。
行内 ``// aiia:i18n-allow-cjk`` 可豁免该行 CJK 字符串。

退出码：0 无违反；1 有硬编码 CJK（stdout 逐行列出位置，stderr 给出汇总）；
2 ``packages/vscode`` 不存在（路径配置错了；脚本报错，不再静默跳过）。
"""

from __future__ import annotations

import re
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))

from js_source_scan import string_literals

ROOT = Path(__file__).resolve().parent.parent
_VSCODE_ROOT = ROOT / "packages" / "vscode"

CJK_RE = re.compile(
    r"["
    r"\u4e00-\u9fff"
    r"\u3040-\u309f"
    r"\u30a0-\u30ff"
    r"\uac00-\ud7af"
    r"]"
)

ALLOW_MARKER = "aiia:i18n-allow-cjk"

_SKIP_PREFIXES: tuple[str, ...] = (
    "packages/vscode/dist/",
    "packages/vscode/node_modules/",
    "packages/vscode/out/",
    "packages/vscode/.vscode-test/",
    "packages/vscode/vendor/",
    "packages/vscode/mathjax/",
    "packages/vscode/test/",
)


def _iter_ts_source_files() -> list[Path]:
    if not _VSCODE_ROOT.exists():
        return []
    paths: list[Path] = []
    for path in sorted(_VSCODE_ROOT.rglob("*.ts")):
        if path.name.endswith(".d.ts"):
            continue
        rel = path.relative_to(ROOT).as_posix()
        if any(rel.startswith(prefix) for prefix in _SKIP_PREFIXES):
            continue
        paths.append(path)
    return paths


def scan_file(path: Path) -> list[tuple[int, str]]:
    """Return a list of (line_number, literal) violations for a given file."""
    try:
        src = path.read_text(encoding="utf-8")
    except FileNotFoundError:
        return []
    lines = src.split("\n")
    return [
        (literal.line, literal.text)
        for literal in string_literals(src)
        if CJK_RE.search(literal.text) and ALLOW_MARKER not in lines[literal.line - 1]
    ]


def collect_violations() -> list[tuple[Path, int, str]]:
    offenders: list[tuple[Path, int, str]] = []
    for path in _iter_ts_source_files():
        for line, literal in scan_file(path):
            offenders.append((path, line, literal))
    return offenders


def main(argv: list[str] | None = None) -> int:
    if not _VSCODE_ROOT.exists():
        rel = _VSCODE_ROOT.relative_to(ROOT).as_posix()
        print(
            f"ERROR: VS Code extension root not found: {rel}\n"
            f"  Resolved absolute path: {_VSCODE_ROOT}\n"
            f"  This is a configuration drift, not 'OK' — packages/vscode is\n"
            f"  the project's VS Code extension surface; it either moved\n"
            f"  (update _VSCODE_ROOT in scripts/check_i18n_ts_no_cjk.py) or\n"
            f"  got accidentally deleted. Failing loud (exit 2) instead of\n"
            f"  silently skipping.",
            file=sys.stderr,
        )
        return 2
    violations = collect_violations()
    for path, line, literal in violations:
        rel = path.relative_to(ROOT).as_posix()
        snippet = literal if len(literal) < 80 else literal[:77] + "..."
        print(f"{rel}:{line}: hardcoded CJK string literal: {snippet!r}")
    if violations:
        print(
            f"\nFound {len(violations)} hardcoded CJK string literal(s) in "
            f"packages/vscode/*.ts. Wrap user-visible text in vscode.l10n.t(...) "
            f"and add the English source string to packages/vscode/l10n/"
            f"bundle.l10n.json (and matching locale bundles), or tag the line "
            f"with '// {ALLOW_MARKER}' if the literal is deliberately hardcoded.",
            file=sys.stderr,
        )
        return 1
    print("OK: no hardcoded CJK string literals in packages/vscode/*.ts")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
