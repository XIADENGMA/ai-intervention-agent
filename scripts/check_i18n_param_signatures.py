#!/usr/bin/env python3
"""对账静态 ``t('key', { … })`` 调用与 locale 值里的占位符签名。

Runtime 缺参时仍显示字面 ``{name}``，typo 不易察觉。本脚本比较 call site
传入的参数名与 ``en.json`` 中同一 key 的 ``{{name}}`` / ICU 占位符集合，
报告 missing、extra 或 unknown key。

只解析字面 key 与可静态展开的 object 实参；动态 key、spread 等跳过。

默认 warn（exit 0）；``--strict`` 有 mismatch 时 exit 1。

退出码：``0`` 无问题或 warn；``1`` strict 下有问题；``2`` 源 locale 文件缺失。
"""

from __future__ import annotations

import argparse
import json
import re
import sys
from pathlib import Path
from typing import Any

ROOT = Path(__file__).resolve().parent.parent

WEB_LOCALES_DIR = ROOT / "src" / "ai_intervention_agent" / "static" / "locales"
VSCODE_LOCALES_DIR = ROOT / "packages" / "vscode" / "locales"
WEB_JS_DIR = ROOT / "src" / "ai_intervention_agent" / "static" / "js"
VSCODE_PKG_DIR = ROOT / "packages" / "vscode"
TEMPLATES_DIR = ROOT / "src" / "ai_intervention_agent" / "templates"


VENDOR_JS = {
    "mathjax-loader.js",
    "tex-mml-chtml.js",
    "lottie.min.js",
}


_T_CALL_RE = re.compile(
    r"""
    (?<![.\w])
    (?:_?tl?|hostT|__vuT|__domSecT|__ncT|tOrFallback)
    \(
      \s*
      (['"])([a-zA-Z][a-zA-Z0-9_.]+)\1        # literal key
      \s*
      (?:,\s*(\{(?:[^{}]|\{[^{}]*\})*\}))?    # optional object literal arg
      \s*\)
    """,
    re.VERBOSE,
)


_SHORTHAND_KEY_RE = re.compile(r"^['\"]?([A-Za-z_][A-Za-z0-9_]*)['\"]?$")


def _extract_param_names(obj_body: str) -> set[str]:
    """Parse the object literal body between ``{`` and ``}`` and
    return the set of top-level key names."""
    inner = obj_body.strip().removeprefix("{").removesuffix("}").strip()
    if not inner:
        return set()
    if "..." in inner:
        return {"__aiia_param_spread__"}

    out: set[str] = set()
    depth = 0
    paren_depth = 0
    buf: list[str] = []

    parts: list[str] = []
    for ch in inner:
        if ch in "{[":
            depth += 1
        elif ch in "}]":
            depth -= 1
        elif ch == "(":
            paren_depth += 1
        elif ch == ")":
            paren_depth -= 1
        if ch == "," and depth == 0 and paren_depth == 0:
            parts.append("".join(buf))
            buf = []
        else:
            buf.append(ch)
    if buf:
        parts.append("".join(buf))

    for part in parts:
        part = part.strip()
        if not part:
            continue

        colon_idx = -1
        d = 0
        pd = 0
        for i, ch in enumerate(part):
            if ch in "{[":
                d += 1
            elif ch in "}]":
                d -= 1
            elif ch == "(":
                pd += 1
            elif ch == ")":
                pd -= 1
            elif ch == ":" and d == 0 and pd == 0:
                colon_idx = i
                break
        key_expr = part[:colon_idx] if colon_idx >= 0 else part
        m = _SHORTHAND_KEY_RE.match(key_expr.strip())
        if m:
            out.add(m.group(1))
        else:
            return {"__aiia_param_dynamic__"}
    return out


_MUSTACHE_RE = re.compile(r"\{\{\s*([A-Za-z_][A-Za-z0-9_]*)\s*\}\}")

_ICU_HEAD_RE = re.compile(
    r"(?<!\{)\{\s*([A-Za-z_][A-Za-z0-9_]*)\s*,\s*"
    r"(?:plural|select|selectordinal|number|date|time|ordinal)\b",
)


def _placeholders_in(text: str) -> set[str]:
    return set(_MUSTACHE_RE.findall(text)) | set(_ICU_HEAD_RE.findall(text))


def _load_json(path: Path) -> Any:
    return json.loads(path.read_text(encoding="utf-8"))


def _flatten(data: Any, prefix: str = "") -> dict[str, str]:
    """Flatten nested dicts into dotted keys → leaf string."""
    out: dict[str, str] = {}
    if isinstance(data, dict):
        for k, v in data.items():
            p = f"{prefix}.{k}" if prefix else k
            if isinstance(v, dict):
                out.update(_flatten(v, p))
            elif isinstance(v, str):
                out[p] = v
    return out


_BLOCK_COMMENT_RE = re.compile(r"/\*.*?\*/", re.DOTALL)


def _strip_source_comments(text: str) -> str:
    """Zero out ``//`` line comments and ``/* ... */`` block comments
    while preserving line offsets, so regex line-number math stays
    accurate and we don't false-positive on example snippets inside
    docstrings / contributor comments."""

    def _blank_block(m: re.Match[str]) -> str:
        s = m.group(0)
        return "".join("\n" if ch == "\n" else " " for ch in s)

    out_lines: list[str] = []
    for line in text.split("\n"):
        idx = line.find("//")
        out_lines.append(line if idx == -1 else line[:idx] + " " * (len(line) - idx))
    intermediate = "\n".join(out_lines)

    return _BLOCK_COMMENT_RE.sub(_blank_block, intermediate)


def _iter_call_sites(path: Path) -> list[tuple[int, str, str | None]]:
    """Yield ``(lineno, key, obj_body_or_None)`` for every t() call."""
    raw = path.read_text(encoding="utf-8", errors="ignore")
    text = _strip_source_comments(raw)
    results: list[tuple[int, str, str | None]] = []
    for m in _T_CALL_RE.finditer(text):
        lineno = text.count("\n", 0, m.start()) + 1
        results.append((lineno, m.group(2), m.group(3)))
    return results


def _collect_surface(
    label: str,
    files: list[Path],
    placeholders: dict[str, set[str]],
    locale_known_keys: set[str],
) -> list[dict[str, Any]]:
    """Return list of mismatch dicts for a surface (web or vscode)."""
    issues: list[dict[str, Any]] = []
    for path in files:
        if not path.is_file():
            continue
        if path.name in VENDOR_JS:
            continue
        rel = path.relative_to(ROOT)
        for lineno, key, obj_body in _iter_call_sites(path):
            if key not in locale_known_keys:
                issues.append(
                    {
                        "file": str(rel),
                        "line": lineno,
                        "key": key,
                        "kind": "unknown-key",
                        "missing": [],
                        "extra": [],
                    }
                )
                continue
            expected = placeholders.get(key, set())
            if obj_body is None:
                provided: set[str] = set()
            else:
                provided = _extract_param_names(obj_body)

            if (
                "__aiia_param_spread__" in provided
                or "__aiia_param_dynamic__" in provided
            ):
                continue

            missing = sorted(expected - provided)
            extra = sorted(provided - expected)
            if not missing and not extra:
                continue
            kind = (
                "missing-params"
                if missing and not extra
                else ("extra-params" if extra and not missing else "both")
            )
            issues.append(
                {
                    "file": str(rel),
                    "line": lineno,
                    "key": key,
                    "kind": kind,
                    "missing": missing,
                    "extra": extra,
                }
            )
    return issues


def _scan_web() -> list[dict[str, Any]]:
    """Scan Web UI JS; ``en.json`` 存在性由 ``main()`` 开头检查。"""
    en = WEB_LOCALES_DIR / "en.json"
    flat = _flatten(_load_json(en))
    placeholders = {k: _placeholders_in(v) for k, v in flat.items()}
    files: list[Path] = []
    if WEB_JS_DIR.is_dir():
        files.extend(
            p for p in sorted(WEB_JS_DIR.glob("*.js")) if ".min." not in p.name
        )
    return _collect_surface("web", files, placeholders, set(flat.keys()))


def _scan_vscode() -> list[dict[str, Any]]:
    """Scan VS Code 扩展源码；``en.json`` 存在性由 ``main()`` 开头检查。"""
    en = VSCODE_LOCALES_DIR / "en.json"
    flat = _flatten(_load_json(en))
    placeholders = {k: _placeholders_in(v) for k, v in flat.items()}
    targets = (
        "webview-ui.js",
        "slash-commands.js",
        "webview-settings-ui.js",
        "webview-notify-core.js",
        "webview.ts",
        "extension.ts",
        "notification-providers.ts",
        "applescript-executor.ts",
        "i18n.js",
    )
    files = [VSCODE_PKG_DIR / name for name in targets]
    return _collect_surface("vscode", files, placeholders, set(flat.keys()))


def scan() -> dict[str, list[dict[str, Any]]]:
    return {
        "web": _scan_web(),
        "vscode": _scan_vscode(),
    }


def _format_human(report: dict[str, list[dict[str, Any]]]) -> str:
    lines: list[str] = []
    for label, issues in report.items():
        lines.append(f"[{label}] {len(issues)} param-signature issue(s)")
        for it in issues[:50]:
            parts = []
            if it["missing"]:
                parts.append("missing=" + ",".join(it["missing"]))
            if it["extra"]:
                parts.append("extra=" + ",".join(it["extra"]))
            if not parts:
                parts.append(it["kind"])
            lines.append(
                f"  • {it['file']}:{it['line']}  key={it['key']}  {' '.join(parts)}"
            )
        if len(issues) > 50:
            lines.append(f"  ...({len(issues) - 50} more)")
    return "\n".join(lines) if lines else "No issues."


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(
        description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter
    )
    parser.add_argument(
        "--strict",
        action="store_true",
        help="Exit 1 if any mismatch is found (default: warn-only, exit 0).",
    )
    parser.add_argument(
        "--json",
        action="store_true",
        help="Emit machine-readable JSON instead of a human report.",
    )
    args = parser.parse_args(argv)

    required_paths = [
        (WEB_LOCALES_DIR / "en.json", "Web UI 源 locale"),
        (VSCODE_LOCALES_DIR / "en.json", "VS Code 源 locale"),
    ]
    missing = [(path, label) for path, label in required_paths if not path.is_file()]
    if missing:
        print(
            "ERROR: missing required source locale(s) (configuration drift, "
            "not 'OK' — failing loud on path drift, mirrors check_locales.py):",
            file=sys.stderr,
        )
        for path, label in missing:
            try:
                rel = path.relative_to(ROOT).as_posix()
            except ValueError:
                rel = str(path)
            print(
                f"  - {label}: {rel}\n    Resolved absolute path: {path}",
                file=sys.stderr,
            )
        print(
            "\nThese resources are i18n single-source-of-truth — every key\n"
            "and placeholder in the call-site / locale-value diff comes from\n"
            "them. If a refactor moved them, update WEB_LOCALES_DIR /\n"
            "VSCODE_LOCALES_DIR at the top of this script (and any matching\n"
            "CI gate path).",
            file=sys.stderr,
        )
        return 2

    try:
        report = scan()
    except Exception as exc:
        print(f"check_i18n_param_signatures: scan failed: {exc}", file=sys.stderr)
        return 1

    if args.json:
        print(json.dumps(report, ensure_ascii=False, indent=2, sort_keys=True))
    else:
        print(_format_human(report))

    total = sum(len(v) for v in report.values())
    if total > 0 and args.strict:
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main())
