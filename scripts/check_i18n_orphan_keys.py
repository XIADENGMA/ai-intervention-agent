#!/usr/bin/env python3
"""扫描 locale JSON 里没人引用的 i18n key（孤儿 key）。

孤儿 key 是 locale JSON 里有、但下面几处都没引用的 key：
  * ``templates/web_ui.html`` 里的 ``data-i18n[-*]="..."`` 属性；
  * ``static/js/*.js`` 里的 ``t('key')`` 和 ``__…T('key')`` 调用（只扫这一层，不进
    子目录；跳过 vendor 和 ``.min.`` 文件）。页面 JS 迁到 Rust 以后，这里只剩留下来的几个共享脚本；
  * ``crates/aiia-ui*/src`` 和服务端 crate ``crates/ai-intervention-agent/src`` 里的非测试
    字符串字面量：字面量等于某个 key，就算引用了它。页面的 Rust 代码把 key 放在常量、表和
    结构体字段里，不一定写在 ``t("key")`` 调用里，所以按字面量而不是按调用形状判断。
    注释和测试代码（``#[cfg(test)]``、``tests.rs`` 等）不算；字面量里的 ``data-i18n``
    属性算（Rust 里拼出的 HTML 片段）；
  * ``packages/vscode/`` 下 ``webview-ui.js``、``slash-commands.js``、
    ``webview-settings-ui.js``、``webview-notify-core.js``、``webview.ts``、
    ``extension.ts``、``notification-providers.ts``、``applescript-executor.ts``
    里的同样调用。

``.github/workflows/test.yml`` 的 ``tools`` 作业会运行本脚本，但只把结果当提示：默认只打印
警告，退出码是 0。这样 key 暂时没人引用时，后面的检查照常运行；贡献者在本地重命名 key 时，也能
直接看到差异。要让孤儿 key 导致失败，加 ``--strict``。

拼出来的 key（``format!("status.{kind}")`` 之类）扫不到，放在 ``scan()`` 里的
``_WEB_RESERVED_DYNAMIC`` 里。

没人读、但有意留在 locale 里的 key 放在 ``WEB_KEPT_UNREAD``，每个 key 带一句留下的理由。
``tests/test_i18n_orphan_keys.py`` 保证这些 key 还在 locale 里、仍然没人读：有人读了，
就把它移出这张表。

用法：
    python scripts/check_i18n_orphan_keys.py           # 只警告
    python scripts/check_i18n_orphan_keys.py --strict  # 有孤儿 key 就以退出码 1 结束
    python scripts/check_i18n_orphan_keys.py --json    # 输出 JSON，给程序读

退出码：``0`` 扫描完成（默认），或 ``--strict`` 下没有孤儿 key；
``1`` ``--strict`` 下有孤儿 key，或扫描出错。
"""

from __future__ import annotations

import argparse
import json
import re
import sys
from pathlib import Path
from typing import Any

sys.path.insert(0, str(Path(__file__).resolve().parent))

from rs_source_scan import rust_sources, string_literals

ROOT = Path(__file__).resolve().parent.parent

WEB_LOCALES_DIR = ROOT / "src" / "ai_intervention_agent" / "static" / "locales"
VSCODE_LOCALES_DIR = ROOT / "packages" / "vscode" / "locales"
WEB_TEMPLATES_DIR = ROOT / "src" / "ai_intervention_agent" / "templates"
WEB_JS_DIR = ROOT / "src" / "ai_intervention_agent" / "static" / "js"
VSCODE_PKG_DIR = ROOT / "packages" / "vscode"

#: The Rust sources that may name a key of the Web UI locale, as globs under the repository root.
RUST_SRC_GLOBS = ("crates/aiia-ui*/src", "crates/ai-intervention-agent/src")

#: Web locale keys that no code reads and that stay in the locale files on purpose. The old page
#: read each one in a branch that the Rust page does not have. Deleting a key would change the
#: bytes of the locale files, and the goldens of the page and of the static routes and the vectors
#: `pages_templates`, `s1b_template` and `ui_i18n` pin those bytes. The oracle that recorded them
#: is read only, so a deletion has nothing to re-record from.
WEB_KEPT_UNREAD: dict[str, str] = {
    "settings.resetCancelled": (
        "the old page logged it with console.debug after a cancelled confirm; "
        "the Rust page logs nothing there"
    ),
    "settings.resetFeedbackCancelled": (
        "the old page logged it with console.debug after a cancelled confirm; "
        "the Rust page logs nothing there"
    ),
    "shortcuts.notifyBody": (
        "the old showHelp sent it as a notification when the help sheet was missing or failed; "
        "the Rust page always has the sheet, and gap_page_a_static.rs still checks the text"
    ),
    "shortcuts.notifyTitle": (
        "the old showHelp sent it as a notification when the help sheet was missing or failed; "
        "the Rust page always has the sheet"
    ),
    "shortcuts.submitFeedback": (
        "the old showHelp fallback printed it in a box on the console; "
        "the sheet of the Rust page lists submitCtrlEnter and submitEnter instead"
    ),
    "status.waiting": (
        "the old page wrote it in the catch of renderSproutFallback; "
        "the Rust page sets fixed markup, which cannot fail"
    ),
}


DATA_I18N_RE = re.compile(
    r"""data-i18n(?:-(?:html|title|placeholder|alt|aria-label|value))?\s*=\s*"([^"]+)\"""",
)


JS_T_CALL_RE = re.compile(
    # Includes AIIA_I18N.t, tOrFallback, and local t/ hostT aliases.
    r"""(?:(?<![.\w])(?:_?tl?|hostT|__vuT|__domSecT|__ncT|_resolveLabel|tOrFallback)|AIIA_I18N\.t)\(\s*['"]([a-zA-Z][a-zA-Z0-9_.]+)['"]\s*[,)]""",
)


_BLOCK_COMMENT_RE = re.compile(r"/\*.*?\*/", re.DOTALL)


def _strip_source_comments(text: str) -> str:
    """Zero out ``//`` line comments and ``/* ... */`` block comments while
    preserving line offsets so ``find()``-based offsets in callers stay
    accurate. Keep semantics aligned with ``check_i18n_param_signatures.py``."""

    def _blank_block(m: re.Match[str]) -> str:
        s = m.group(0)
        return "".join("\n" if ch == "\n" else " " for ch in s)

    out_lines: list[str] = []
    for line in text.split("\n"):
        idx = line.find("//")
        out_lines.append(line if idx == -1 else line[:idx] + " " * (len(line) - idx))
    intermediate = "\n".join(out_lines)

    return _BLOCK_COMMENT_RE.sub(_blank_block, intermediate)


VENDOR_JS = {
    "mathjax-loader.js",
    "tex-mml-chtml.js",
    "lottie.min.js",
}


def _load_json(path: Path) -> Any:
    return json.loads(path.read_text(encoding="utf-8"))


def _flatten_keys(data: Any, prefix: str = "") -> set[str]:
    out: set[str] = set()
    if isinstance(data, dict):
        for k, v in data.items():
            p = f"{prefix}.{k}" if prefix else k
            if isinstance(v, dict):
                out |= _flatten_keys(v, p)
            else:
                out.add(p)
    return out


def _collect_rust_used(known_keys: set[str], root: Path = ROOT) -> set[str]:
    """Keys of ``known_keys`` that a non-test string literal names, whole or in ``data-i18n``."""
    used: set[str] = set()
    for path in rust_sources(root, RUST_SRC_GLOBS):
        src = path.read_text(encoding="utf-8", errors="ignore")
        for literal in string_literals(src):
            if literal.in_test or literal.kind != "str":
                continue
            if literal.text in known_keys:
                used.add(literal.text)
            used.update(DATA_I18N_RE.findall(literal.text))
    return used


def _collect_web_used(known_keys: set[str] | None = None) -> set[str]:
    """Scan HTML templates, static JS and Rust sources for every referenced i18n key.

    ``known_keys`` are the keys of the locale. Without them the Rust sources are not read,
    because a literal is a reference only when it equals a key."""
    used: set[str] = set()
    template = WEB_TEMPLATES_DIR / "web_ui.html"
    if template.is_file():
        html = template.read_text(encoding="utf-8", errors="ignore")
        used.update(DATA_I18N_RE.findall(html))
    if WEB_JS_DIR.is_dir():
        for js in sorted(WEB_JS_DIR.glob("*.js")):
            if ".min." in js.name or js.name in VENDOR_JS:
                continue
            src = _strip_source_comments(
                js.read_text(encoding="utf-8", errors="ignore")
            )
            used.update(JS_T_CALL_RE.findall(src))
    if known_keys:
        used |= _collect_rust_used(known_keys, ROOT)
    return used


def _collect_vscode_used() -> set[str]:
    """Scan the VS Code extension sources in ``targets`` for every referenced i18n key."""
    used: set[str] = set()
    targets = (
        "webview-ui.js",
        "slash-commands.js",
        "webview-settings-ui.js",
        "webview-notify-core.js",
        "webview.ts",
        "extension.ts",
        "notification-providers.ts",
        "applescript-executor.ts",
    )
    for name in targets:
        path = VSCODE_PKG_DIR / name
        if path.is_file():
            text = _strip_source_comments(
                path.read_text(encoding="utf-8", errors="ignore")
            )
            used.update(JS_T_CALL_RE.findall(text))
    return used


def scan() -> dict[str, dict]:
    """Return a structured report for both surfaces."""

    _WEB_RESERVED_DYNAMIC: set[str] = {
        "settings.customSound.errors.invalidMime",
        "settings.customSound.errors.tooLarge",
        "settings.customSound.errors.readFailed",
        "settings.customSound.errors.storageFailed",
        "settings.customSound.errors.decodeFailed",
        "settings.customSound.errors.durationTooLong",
        "settings.customSound.uploaded",
        "status.networkError",
        "status.networkOffline",
        "status.requestTimeout",
        "status.serverResponseInvalid",
        "status.uiRenderingError",
        "status.unauthorized",
        "status.serviceUnavailable",
        "status.badGateway",
        "status.serviceOverloaded",
        "status.gatewayTimeout",
    }

    report: dict[str, dict] = {}

    web_en = WEB_LOCALES_DIR / "en.json"
    if web_en.is_file():
        web_total = _flatten_keys(_load_json(web_en))
        web_used = _collect_web_used(web_total)
        report["web"] = {
            "orphans": sorted(
                web_total - web_used - _WEB_RESERVED_DYNAMIC - set(WEB_KEPT_UNREAD)
            ),
            "total_keys": len(web_total),
            "used_keys": len(web_used),
        }

    vscode_used = _collect_vscode_used()
    vscode_en = VSCODE_LOCALES_DIR / "en.json"
    if vscode_en.is_file():
        vscode_total = _flatten_keys(_load_json(vscode_en))
        report["vscode"] = {
            "orphans": sorted(vscode_total - vscode_used),
            "total_keys": len(vscode_total),
            "used_keys": len(vscode_used),
        }

    return report


def _format_human(report: dict[str, dict]) -> str:
    lines: list[str] = []
    for label, data in report.items():
        orphans = data["orphans"]
        header = (
            f"[{label}] {len(orphans)} orphan key(s) "
            f"({data['used_keys']} used / {data['total_keys']} total)"
        )
        lines.append(header)
        for k in orphans[:30]:
            lines.append(f"  • {k}")
        if len(orphans) > 30:
            lines.append(f"  ...({len(orphans) - 30} more)")
    return "\n".join(lines) if lines else "No locales scanned."


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(
        description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter
    )
    parser.add_argument(
        "--strict",
        action="store_true",
        help="有孤儿 key 就以退出码 1 结束（默认只警告，退出码 0）。",
    )
    parser.add_argument(
        "--json",
        action="store_true",
        help="输出 JSON，不输出给人看的报告。",
    )
    args = parser.parse_args(argv)

    try:
        report = scan()
    except Exception as exc:
        print(f"check_i18n_orphan_keys: scan failed: {exc}", file=sys.stderr)
        return 1

    if args.json:
        print(json.dumps(report, ensure_ascii=False, indent=2, sort_keys=True))
    else:
        print(_format_human(report))

    total_orphans = sum(len(d["orphans"]) for d in report.values())
    if total_orphans > 0 and args.strict:
        return 1

    return 0


if __name__ == "__main__":
    sys.exit(main())
