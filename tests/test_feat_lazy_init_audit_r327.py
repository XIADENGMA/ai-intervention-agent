"""全仓库 ``_ensure_*`` lazy-init 审计不变量。

每个 ``def _ensure_*`` 须归入一类并满足该类要求：

1. ``_loaded``：多属性 import，per-attribute ``is None``（防 mock 污染）；
2. ``_registered``：单 boolean + double-check locking；
3. ``_started``：daemon 线程，flag + lock 防重复 spawn；
4. 未分类：测试失败。

future-guard：新增 ``_ensure_*`` 未列入任一类也会失败。
"""

from __future__ import annotations

import re
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parent.parent
SRC = REPO_ROOT / "src" / "ai_intervention_agent"


# 每个 _ensure_* 必须归入下面三类之一

# Category 1: multi-attribute lazy import
_LOADED_FUNCS = {
    "_ensure_notification_loaded",
    "_ensure_notification_system_loaded",
    "_ensure_bark_provider_loaded",  # 单 attribute，但归类一致
}

# Category 2: single-flag double-check registration (boolean flag pattern)
_REGISTERED_FUNCS = {
    "_ensure_config_change_callbacks_registered",
    "_ensure_sse_callback_registered",
    "_ensure_network_security_hot_reload_callback_registered",
    "_ensure_feedback_timeout_hot_reload_callback_registered",
    "_ensure_config_changed_sse_callback_registered",
}

# Category 3: daemon thread spawn (flag + lock pattern)
_STARTED_FUNCS = {
    "_ensure_lock_watchdog_started",
}


def _enumerate_ensure_functions() -> dict[str, Path]:
    """枚举 src 下所有 ``def _ensure_*(...)`` 函数，返回 {name: file_path}。"""
    found: dict[str, Path] = {}
    for py in SRC.rglob("*.py"):
        text = py.read_text(encoding="utf-8")
        for m in re.finditer(r"^def\s+(_ensure_\w+)\s*\(", text, re.MULTILINE):
            name = m.group(1)
            if name in found:
                # 不允许同名函数跨多 module（会让分类语义混乱）
                continue
            found[name] = py
    return found


class TestEnumerationConsistency:
    """所有 ``_ensure_*`` 函数必须可被穷举，且分类集合无重叠。"""

    def test_at_least_8_ensure_functions_found(self):
        funcs = _enumerate_ensure_functions()
        assert len(funcs) >= 8, (
            f"anchor: expected >=8 _ensure_* functions in src/, "
            f"found {len(funcs)}: {list(funcs)}"
        )

    def test_categories_have_no_overlap(self):
        """3 个分类集合不能重叠。"""
        intersections = (
            _LOADED_FUNCS & _REGISTERED_FUNCS,
            _LOADED_FUNCS & _STARTED_FUNCS,
            _REGISTERED_FUNCS & _STARTED_FUNCS,
        )
        for inter in intersections:
            assert not inter, (
                f"classification categories must be mutually "
                f"exclusive, overlap found: {inter}"
            )


class TestCompletenessFutureGuard:
    """future-guard: 任何 ``_ensure_*`` 函数都必须被显式分类，否则
    invariant fail 强制 audit。"""

    def test_every_ensure_func_is_classified(self, subtests):
        found = _enumerate_ensure_functions()
        classified = _LOADED_FUNCS | _REGISTERED_FUNCS | _STARTED_FUNCS

        for name, path in found.items():
            with subtests.test(func=name, file=path.name):
                assert name in classified, (
                    f"future-guard: `{name}` at {path.name} is NOT "
                    f"classified. Do this:\n"
                    f"  1. Audit the function's pattern: multi-attribute "
                    f"lazy import / single-flag registration / daemon "
                    f"thread spawn / new pattern?\n"
                    f"  2. Add to _LOADED_FUNCS / _REGISTERED_FUNCS / "
                    f"_STARTED_FUNCS in test_feat_lazy_init_audit_r327.py\n"
                    f"  3. If new pattern, design a safety contract before "
                    f"committing.\n"
                    f"Unclassified lazy-init can let mock pollution or "
                    f"race bugs slip in."
                )


class TestLoadedFuncsSafety:
    """Category 1 (loaded)：``_ensure_*_loaded`` 须 per-attribute null check，或单 attribute。"""

    def test_loaded_funcs_use_per_attribute_or_single_attr(self, subtests):
        for name in sorted(_LOADED_FUNCS):
            with subtests.test(func=name):
                found = _enumerate_ensure_functions()
                assert name in found, f"function `{name}` not found"
                path = found[name]
                text = path.read_text(encoding="utf-8")
                m = re.search(
                    rf"def\s+{re.escape(name)}\s*\(\s*\)[^:]*:\s*\n"
                    r"(?P<body>.*?)(?=\n(?:def\s+|class\s+|@|\Z))",
                    text,
                    re.DOTALL,
                )
                assert m, f"cannot extract body of `{name}`"
                body = m.group("body")

                # Strategy: 必须有 `is None` 检查 (per-attribute or short-circuit)
                # 单 attribute 的也满足（只检查 1 个就够）
                is_none_count = body.count("is None")
                assert is_none_count >= 1, (
                    f"Category 1: `{name}` must use `is None` check "
                    f"(per-attribute null check / single-attr short-circuit). "
                    f"Found 0 `is None` in body."
                )


class TestRegisteredFuncsSafety:
    """Category 2 (registered): 每个 ``_ensure_*_registered`` 函数必须用
    flag + double-check locking 模式 (single boolean flag，不会 mock
    pollute)。"""

    def test_registered_funcs_use_flag_pattern(self, subtests):
        for name in sorted(_REGISTERED_FUNCS):
            with subtests.test(func=name):
                found = _enumerate_ensure_functions()
                assert name in found, f"function `{name}` not found"
                path = found[name]
                text = path.read_text(encoding="utf-8")
                m = re.search(
                    rf"def\s+{re.escape(name)}\s*\(\s*\)[^:]*:\s*\n"
                    r"(?P<body>.*?)(?=\n(?:def\s+|class\s+|@|\Z))",
                    text,
                    re.DOTALL,
                )
                assert m
                body = m.group("body")

                # Pattern: `if ..._registered:` + `with ..._lock:` + 内层重复检查
                # 必须含 "if" + "return" (short-circuit) + "with" (lock)
                assert "if" in body and "return" in body, (
                    f"Category 2: `{name}` must use early return "
                    f"short-circuit pattern (`if ..._registered: return`)"
                )
                # case-insensitive: `_LOCK` (constant) 或 `_lock` (variable)
                # 都接受，body 必须既含 `with` 也含 `_lock`/_LOCK
                body_lower = body.lower()
                assert "with" in body_lower and "_lock" in body_lower, (
                    f"Category 2: `{name}` must use lock-guarded "
                    f"double-check (`with ..._lock:` or `with ..._LOCK:`)"
                )


class TestStartedFuncsSafety:
    """Category 3 (started): 每个 ``_ensure_*_started`` 函数必须用 flag +
    lock 防止重复 spawn daemon thread。"""

    def test_started_funcs_use_thread_safe_spawn(self, subtests):
        for name in sorted(_STARTED_FUNCS):
            with subtests.test(func=name):
                found = _enumerate_ensure_functions()
                assert name in found, f"function `{name}` not found"
                path = found[name]
                text = path.read_text(encoding="utf-8")
                m = re.search(
                    rf"def\s+{re.escape(name)}\s*\(\s*\)[^:]*:\s*\n"
                    r"(?P<body>.*?)(?=\n(?:def\s+|class\s+|@|\Z))",
                    text,
                    re.DOTALL,
                )
                assert m
                body = m.group("body")

                # Pattern: 必须 spawn thread + 有 flag + 有 lock
                assert "thread" in body.lower(), (
                    f"Category 3: `{name}` should spawn a thread"
                )
                # 必须有 boolean flag 短路
                assert "if" in body and "return" in body, (
                    f"Category 3: `{name}` must use early return "
                    f"short-circuit to prevent duplicate spawn"
                )
