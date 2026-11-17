"""modal/dialog 的 ``keydown`` 监听器必须与 ``removeEventListener`` 成对。

页面级快捷键整条 SPA 生命周期都挂着，不必 remove。弹窗在 open 时 add、close 时 remove；
漏 remove 会累积监听器，hidden 后仍可能触发。

三层不变量：已知 modal/dialog 的 add 有同文件 remove；add/remove 用同一 handler 引用；
新增的 ``document.addEventListener("keydown", ...)`` 须标成长期白名单或 modal 配对。
"""

from __future__ import annotations

import re
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parent.parent
STATIC_JS = REPO_ROOT / "src" / "ai_intervention_agent" / "static" / "js"


# 已审查的 modal/dialog handler add/remove 配对 (file, handler_name)
# 这些 handler 是临时（modal open 时 add, close 时 remove），必须配对
MODAL_DIALOG_PAIRS = frozenset(
    {
        ("app.js", "handleCodePasteModalKeydown"),
        ("image-upload.js", "handleModalKeydown"),
        ("image-upload.js", "_imageModalTabTrapHandler"),
        ("notification-manager.js", "handler"),  # auto-permission temporary listener
        ("settings-manager.js", "this._settingsEscHandler"),
        ("keyboard_shortcut_help.js", "_onTabInOverlay"),
    }
)

# 已审查的 page-level long-lived handler（不需要 remove，整个 SPA 生命周期）。
# 值可以是稳定 handler 名（优先，抗行号漂移）或历史行号哨兵。
PAGE_LEVEL_LONG_LIVED = frozenset(
    {
        ("app.js", "handleGlobalKeydown"),  # 主键盘快捷键 (page-level)
        ("keyboard_shortcut_help.js", "_onKeydown"),  # ? cheatsheet trigger
        ("quick_phrases.js", "_fallbackShortcutHandler"),  # Alt+N fallback
        ("keyboard-shortcuts.js", "handleKeydown"),  # 有 destroy() 配对
        ("feedback_submit_mode.js", None),  # docstring 引用
    }
)


def _find_keydown_add_calls(
    file_path: Path,
) -> list[tuple[int, str]]:
    """找 ``document.addEventListener("keydown", <handler>)`` 调用。

    Returns: list of (line_number, handler_arg). 排除 JSDoc / comment
    引用（行首是 ``*`` / ``//`` 的不算）。
    """
    text = file_path.read_text(encoding="utf-8")
    results: list[tuple[int, str]] = []
    for m in re.finditer(
        r"document\.addEventListener\(\s*['\"]keydown['\"]\s*,\s*([^,)]+)[,)]",
        text,
    ):
        # 提取行首到 match 的起始，判断是否在 comment 内
        line_start = text.rfind("\n", 0, m.start()) + 1
        line_prefix = text[line_start : m.start()].lstrip()
        if line_prefix.startswith(("*", "//")):
            continue
        line_no = text[: m.start()].count("\n") + 1
        handler = m.group(1).strip()
        results.append((line_no, handler))
    return results


def _find_keydown_remove_calls(
    file_path: Path,
) -> list[tuple[int, str]]:
    text = file_path.read_text(encoding="utf-8")
    results: list[tuple[int, str]] = []
    for m in re.finditer(
        r"document\.removeEventListener\(\s*['\"]keydown['\"]\s*,\s*([^,)]+)[,)]",
        text,
    ):
        line_no = text[: m.start()].count("\n") + 1
        handler = m.group(1).strip()
        results.append((line_no, handler))
    return results


class TestLayer1ModalDialogPairing:
    """Layer 1: 每个 modal/dialog keydown handler add 必须有 remove 配对。"""

    def test_all_modal_handlers_have_remove_pair(self, subtests):
        for file_name, handler_name in sorted(MODAL_DIALOG_PAIRS):
            with subtests.test(file=file_name, handler=handler_name):
                py = STATIC_JS / file_name
                assert py.is_file(), f"file `{file_name}` missing"
                text = py.read_text(encoding="utf-8")
                # add 和 remove 都必须含 handler_name
                add_pattern = (
                    rf'document\.addEventListener\(\s*[\'"]keydown[\'"]\s*,\s*'
                    rf"{re.escape(handler_name)}"
                )
                remove_pattern = (
                    rf'document\.removeEventListener\(\s*[\'"]keydown[\'"]\s*,\s*'
                    rf"{re.escape(handler_name)}"
                )
                assert re.search(add_pattern, text), (
                    f"file `{file_name}` no longer has "
                    f"`document.addEventListener('keydown', {handler_name})`"
                )
                assert re.search(remove_pattern, text), (
                    f"file `{file_name}` has "
                    f"`addEventListener('keydown', {handler_name})` but "
                    f"NO matching `removeEventListener` — this is a real "
                    f"event listener leak! Modal open will accumulate "
                    f"handlers each time, causing memory leak + invalid "
                    f"handler firing on hidden modal."
                )


class TestLayer2HandlerNameConsistency:
    """Layer 2: add 和 remove 必须用同一 handler 引用（变量名 / 属性引用），
    不允许 inline function（会让 remove 静默失效，因为函数引用每次不同）。"""

    def test_modal_add_handlers_are_named_references(self, subtests):
        for file_name, handler_name in sorted(MODAL_DIALOG_PAIRS):
            with subtests.test(file=file_name, handler=handler_name):
                # handler_name 不能是 inline function (如 "(e) => {...}" 或
                # "function(e) {...}")
                assert not handler_name.startswith("("), (
                    f"handler `{handler_name}` looks like inline "
                    f"arrow function — removeEventListener will fail to "
                    f"match. Use a named function reference."
                )
                assert not handler_name.startswith("function"), (
                    f"handler `{handler_name}` looks like inline "
                    f"function expression — removeEventListener will fail."
                )


class TestLayer3FutureGuardEnumeration:
    """Layer 3 (future-guard): 任何新 ``document.addEventListener("keydown",
    ...)`` 都必须被显式分类。"""

    def test_every_keydown_add_is_classified(self, subtests):
        # 收集所有 .js 文件内的 document.addEventListener('keydown', X) 调用
        # 排除 .min.js（minified copy, audit 原始 .js 即可）
        all_adds: list[tuple[str, int, str]] = []
        for js in STATIC_JS.glob("*.js"):
            if js.name.endswith(".min.js"):
                continue
            for line_no, handler in _find_keydown_add_calls(js):
                all_adds.append((js.name, line_no, handler))

        # 已分类:
        # (a) MODAL_DIALOG_PAIRS handler_name match
        # (b) PAGE_LEVEL_LONG_LIVED (file, line_no)
        for file_name, line_no, handler in all_adds:
            with subtests.test(file=file_name, line=line_no, handler=handler):
                modal_match = any(
                    file_name == f and handler == h for f, h in MODAL_DIALOG_PAIRS
                )
                page_match = any(
                    file_name == f
                    and (
                        (isinstance(marker, int) and line_no == marker)
                        or (isinstance(marker, str) and handler == marker)
                    )
                    for f, marker in PAGE_LEVEL_LONG_LIVED
                    if marker is not None
                )
                assert modal_match or page_match, (
                    f"future-guard: NEW `document.addEventListener"
                    f"('keydown', ...)` detected at {file_name}:{line_no} "
                    f"with handler `{handler}` — NOT classified. "
                    f"**Action**:\n"
                    f"  (a) If modal/dialog 临时 listener: add to "
                    f"MODAL_DIALOG_PAIRS + add matching removeEventListener\n"
                    f"  (b) If page-level long-lived: add (file, line_no) "
                    f"to PAGE_LEVEL_LONG_LIVED with rationale comment"
                )
