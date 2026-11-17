"""``task_queue.py`` 写锁契约：写路径必须经 ``_watched_write_lock``，不能直接 ``write_lock()``。

五层检查：wrapper 存在并登记 watchdog；``write_lock()`` 仅在 wrapper 内一处；
wrapper 调用 ≥8 且带字面量 label；读写均用 ``with``，禁止裸 acquire/release。
"""

from __future__ import annotations

import re
import sys
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parent.parent
SRC = REPO_ROOT / "src"
if str(SRC) not in sys.path:
    sys.path.insert(0, str(SRC))

_TASK_QUEUE_PY = SRC / "ai_intervention_agent" / "task_queue.py"


class TestLayer1WrapperAnchor:
    """Layer 1: ``_watched_write_lock`` 必须存在，且包含 watchdog 注册 +
    daemon 启动。"""

    def test_task_queue_py_exists(self):
        assert _TASK_QUEUE_PY.is_file()

    def test_watched_write_lock_function_defined(self):
        text = _TASK_QUEUE_PY.read_text(encoding="utf-8")
        assert "def _watched_write_lock(" in text, (
            "anchor: _watched_write_lock function must exist"
        )

    def test_watched_write_lock_is_context_manager(self):
        text = _TASK_QUEUE_PY.read_text(encoding="utf-8")
        m = re.search(
            r"(@contextmanager\s*\n\s*)?def\s+_watched_write_lock\s*\(",
            text,
        )
        assert m, "_watched_write_lock function not found"
        # 抓取 30 行 context 之前
        idx = text.index("def _watched_write_lock(")
        before = text[max(0, idx - 100) : idx]
        assert "@contextmanager" in before, (
            "_watched_write_lock must be decorated with "
            "@contextmanager (so callers can use `with ...:` syntax)"
        )

    def test_watched_write_lock_registers_pending_acquisition(self):
        text = _TASK_QUEUE_PY.read_text(encoding="utf-8")
        m = re.search(
            r"def\s+_watched_write_lock\s*\([^)]*\)[^:]*:\s*\n"
            r"(?P<body>.*?)(?=\n(?:def\s+|class\s+|@|\Z))",
            text,
            re.DOTALL,
        )
        assert m, "cannot locate _watched_write_lock body"
        body = m.group("body")

        assert "_pending_acquisitions" in body, (
            "_watched_write_lock must register call into "
            "_pending_acquisitions for watchdog visibility"
        )
        assert "_pending_acquisitions_lock" in body, (
            "_watched_write_lock must hold "
            "_pending_acquisitions_lock when mutating registry"
        )

    def test_watched_write_lock_starts_watchdog_daemon(self):
        text = _TASK_QUEUE_PY.read_text(encoding="utf-8")
        m = re.search(
            r"def\s+_watched_write_lock\s*\([^)]*\)[^:]*:\s*\n"
            r"(?P<body>.*?)(?=\n(?:def\s+|class\s+|@|\Z))",
            text,
            re.DOTALL,
        )
        assert m
        body = m.group("body")
        assert "_ensure_lock_watchdog_started()" in body, (
            "_watched_write_lock must call "
            "_ensure_lock_watchdog_started() to lazy-start the watchdog daemon"
        )

    def test_watched_write_lock_uses_try_finally(self):
        """``_watched_write_lock`` 须用 try/finally 弹出 ``_pending_acquisitions`` 记录，防 watchdog 误报。"""
        text = _TASK_QUEUE_PY.read_text(encoding="utf-8")
        m = re.search(
            r"def\s+_watched_write_lock\s*\([^)]*\)[^:]*:\s*\n"
            r"(?P<body>.*?)(?=\n(?:def\s+|class\s+|@|\Z))",
            text,
            re.DOTALL,
        )
        assert m
        body = m.group("body")
        assert "try:" in body and "finally:" in body, (
            "_watched_write_lock must use try/finally to guarantee "
            "_pending_acquisitions cleanup even on exception"
        )


class TestLayer2WriteCallSiteRestriction:
    """Layer 2: ``self._lock.write_lock()`` raw 调用只允许出现在
    ``_watched_write_lock`` 函数内 (1 site total)，不允许其他地方直接调用。"""

    def test_write_lock_raw_call_appears_exactly_once(self):
        text = _TASK_QUEUE_PY.read_text(encoding="utf-8")
        # 去掉 triple-quoted docstrings 防止匹配示例代码 / docstring 引用
        text_no_docs = re.sub(
            r'"""[\s\S]*?"""',
            "",
            text,
        )
        # 计数所有 `<obj>.write_lock()` 直接调用（排除 docstring）
        raw_calls = re.findall(r"\w+\.write_lock\(\s*\)", text_no_docs)
        # 但允许 _watched_write_lock 自身的实现，其他 site 必须为 0
        assert len(raw_calls) == 1, (
            f"expected exactly 1 raw write_lock() call (inside "
            f"_watched_write_lock implementation), found {len(raw_calls)}: "
            f"{raw_calls}. All write operations must go through "
            f"_watched_write_lock(self._lock, label) wrapper for "
            f"deadlock-aware watchdog coverage."
        )

    def test_only_write_lock_call_is_inside_wrapper(self):
        """验证那唯一的 ``write_lock()`` 调用确实在 ``_watched_write_lock``
        函数内。"""
        text = _TASK_QUEUE_PY.read_text(encoding="utf-8")
        wrapper_m = re.search(
            r"def\s+_watched_write_lock\s*\([^)]*\)[^:]*:\s*\n"
            r"(?P<body>.*?)(?=\n(?:def\s+|class\s+|@|\Z))",
            text,
            re.DOTALL,
        )
        assert wrapper_m
        wrapper_body = wrapper_m.group("body")
        assert re.search(r"\w+\.write_lock\(\s*\)", wrapper_body), (
            "_watched_write_lock body must contain the single "
            "raw write_lock() invocation"
        )


class TestLayer3WrapperUsageCount:
    """Layer 3: ``_watched_write_lock(self._lock, label)`` 必须有足够多
    使用 site (>=8)，防止退化或意外删除。"""

    def test_wrapper_usage_count_meets_minimum(self):
        text = _TASK_QUEUE_PY.read_text(encoding="utf-8")
        usage = re.findall(
            r"with\s+_watched_write_lock\s*\(\s*self\._lock\s*,\s*['\"]([^'\"]+)['\"]\s*\)",
            text,
        )
        assert len(usage) >= 8, (
            f"expected >=8 _watched_write_lock(self._lock, label) "
            f"usage sites, found {len(usage)}. Labels: {usage}. If you "
            f"reduced lock-protected paths, audit which write operations "
            f"now run lockless."
        )

    def test_known_write_operations_use_wrapper(self):
        """写操作须用 wrapper: add_task / complete_task / remove_task /
        set_active_task / extend_task_deadline。"""
        text = _TASK_QUEUE_PY.read_text(encoding="utf-8")
        required = (
            "add_task",
            "complete_task",
            "remove_task",
            "set_active_task",
            "extend_task_deadline",
        )
        for label in required:
            pattern = rf'with\s+_watched_write_lock\s*\(\s*self\._lock\s*,\s*["\']({label})["\']\s*\)'
            assert re.search(pattern, text), (
                f"required write operation `{label}` must use "
                f"_watched_write_lock(self._lock, '{label}') wrapper. "
                f"Without it, deadlock in {label} won't be detected."
            )


class TestLayer4LabelRequirement:
    """Layer 4: 每个 ``_watched_write_lock`` 调用必须传 label string，不
    允许 None / 空字符串 / 变量。"""

    def test_every_call_has_string_literal_label(self):
        text = _TASK_QUEUE_PY.read_text(encoding="utf-8")
        # 找出所有 _watched_write_lock(self._lock, ???) 调用
        all_calls = re.findall(
            r"with\s+_watched_write_lock\s*\(\s*self\._lock\s*,\s*([^)]+)\)",
            text,
        )
        for arg in all_calls:
            arg_stripped = arg.strip().rstrip(",").strip()
            # label 必须是 string literal "..." 或 '...'
            assert re.match(r"^['\"][^'\"]+['\"]$", arg_stripped), (
                f"_watched_write_lock label must be string "
                f"literal, got: {arg_stripped!r}. Watchdog dump relies on "
                f"label being constant string for grep-ability."
            )


class TestLayer5ReadWriteParity:
    """Layer 5: ``read_lock`` / ``write_lock`` 都必须通过 ``with`` 语句调
    用，不允许 raw ``acquire()`` / ``release()`` 配对模式（会 leak）。"""

    def test_no_raw_acquire_release_on_self_lock(self):
        """task_queue.py 不应有 ``self._lock.read_lock().acquire()`` 或
        ``self._lock.write_lock().acquire()`` 之类 raw 模式。"""
        text = _TASK_QUEUE_PY.read_text(encoding="utf-8")
        for bad in (
            r"\.read_lock\(\)\.acquire",
            r"\.write_lock\(\)\.acquire",
            r"\.read_lock\(\)\.release",
            r"\.write_lock\(\)\.release",
        ):
            assert not re.search(bad, text), (
                f"forbidden raw acquire/release pattern matched "
                f"`{bad}`. All RWLock usage must be via `with` statement to "
                f"prevent lock leak on exception."
            )

    def test_read_lock_calls_use_with_statement(self):
        text = _TASK_QUEUE_PY.read_text(encoding="utf-8")
        # 所有 read_lock() 调用都应该出现在 with statement 中
        read_lock_total = len(re.findall(r"self\._lock\.read_lock\(\s*\)", text))
        read_lock_in_with = len(
            re.findall(r"with\s+self\._lock\.read_lock\(\s*\)", text)
        )
        assert read_lock_total == read_lock_in_with, (
            f"all self._lock.read_lock() calls must be in `with` "
            f"statement (found {read_lock_in_with} `with` vs {read_lock_total} "
            f"total). raw call without `with` leaks lock on exception."
        )
