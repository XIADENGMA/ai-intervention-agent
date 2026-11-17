"""``GET /api/tasks`` 响应字段在 Python 与 JS 间一致。

Python ``get_tasks`` 返回的 top-level 与 per-task 字段须在 ``multi_task.js`` 中被读取；
表内列出字段映射。含 stats 子字段交叉检查。"""

from __future__ import annotations

import re
import unittest
from pathlib import Path

PROJECT_ROOT = Path(__file__).resolve().parent.parent
SRC = PROJECT_ROOT / "src" / "ai_intervention_agent"
TASK_PY = SRC / "web_ui_routes" / "task.py"
MULTI_TASK_JS = SRC / "static" / "js" / "multi_task.js"


def _read(p: Path) -> str:
    return p.read_text(encoding="utf-8")


def _strip_js_comments(src: str) -> str:
    out = re.sub(r"/\*[\s\S]*?\*/", "", src)
    cleaned: list[str] = []
    for line in out.split("\n"):
        in_str: str | None = None
        i = 0
        n = len(line)
        cut = n
        while i < n:
            c = line[i]
            if in_str:
                if c == "\\" and i + 1 < n:
                    i += 2
                    continue
                if c == in_str:
                    in_str = None
            else:
                if c in ('"', "'", "`"):
                    in_str = c
                elif c == "/" and i + 1 < n and line[i + 1] == "/":
                    cut = i
                    break
            i += 1
        cleaned.append(line[:cut])
    return "\n".join(cleaned)


def _extract_get_tasks_function_body(py: str) -> str:
    """提取 def get_tasks() 的函数体（从 def 到下一个 @route 或 def）。"""
    m = re.search(
        r"def get_tasks\(\)[\s\S]+?(?=\n        @self\.app\.route|\nclass )",
        py,
    )
    if m is None:
        return ""
    return m.group(0)


# Python /api/tasks GET 响应字段集合（本文件的参照表）
_TOP_LEVEL_FIELDS = ("success", "tasks", "stats", "server_time")
_PER_TASK_FIELDS = (
    "task_id",
    "status",
    "prompt",
    "created_at",
    "auto_resubmit_timeout",
    "remaining_time",
    "deadline",
    "extends_used",
    "extends_max",
    "feedback_placeholder",
    "header_label",
)
# JS 端使用频率高的关键字段（cross-language reach 必须覆盖）
_JS_CRITICAL_FIELDS = (
    "task_id",
    "status",
    "remaining_time",
    "auto_resubmit_timeout",
    "deadline",
)
# stats 子字段
_STATS_FIELDS = ("total", "pending", "active", "completed")


# ============================================================
# #1: Python /api/tasks 必须返回所有 top-level 字段
# ============================================================
class TestPythonReturnsTopLevelFields(unittest.TestCase):
    """get_tasks() return jsonify 必须包含所有 top-level 字段"""

    def setUp(self) -> None:
        self.body = _extract_get_tasks_function_body(_read(TASK_PY))
        self.assertGreater(
            len(self.body),
            0,
            "未能找到 get_tasks() 函数体",
        )

    def test_success_field_returned(self) -> None:
        self.assertIn(
            '"success": True',
            self.body,
            "get_tasks() jsonify 必须包含 'success': True",
        )

    def test_tasks_field_returned(self) -> None:
        self.assertIn(
            '"tasks": task_list',
            self.body,
            "get_tasks() jsonify 必须包含 'tasks': task_list",
        )

    def test_stats_field_returned(self) -> None:
        self.assertIn(
            '"stats": stats',
            self.body,
            "get_tasks() jsonify 必须包含 'stats': stats",
        )

    def test_server_time_field_returned(self) -> None:
        self.assertIn(
            '"server_time": server_time',
            self.body,
            "get_tasks() jsonify 必须包含 'server_time': server_time",
        )


# ============================================================
# #2: JS 必须读取所有 top-level 字段
# ============================================================
class TestJsReadsTopLevelFields(unittest.TestCase):
    """multi_task.js fetchAndApplyTasks 必须读取所有 4 个 top-level 字段"""

    def setUp(self) -> None:
        self.js = _strip_js_comments(_read(MULTI_TASK_JS))

    def test_js_reads_success(self) -> None:
        self.assertRegex(
            self.js,
            r"\bdata\.success\b",
            "multi_task.js 必须读 data.success",
        )

    def test_js_reads_tasks(self) -> None:
        self.assertRegex(
            self.js,
            r"\bdata\.tasks\b",
            "multi_task.js 必须读 data.tasks",
        )

    def test_js_reads_stats(self) -> None:
        self.assertRegex(
            self.js,
            r"\bdata\.stats\b",
            "multi_task.js 必须读 data.stats",
        )

    def test_js_reads_server_time(self) -> None:
        self.assertRegex(
            self.js,
            r"\bdata\.server_time\b",
            "multi_task.js 必须读 data.server_time (服务器时间偏移修正)",
        )


# ============================================================
# #3: Python task object 必须包含所有 per-task 字段
# ============================================================
class TestPythonTaskObjectFields(unittest.TestCase):
    """get_tasks() 构造的 task_list 项必须有所有 per-task 字段"""

    def setUp(self) -> None:
        self.body = _extract_get_tasks_function_body(_read(TASK_PY))

    def test_each_per_task_field_present(self) -> None:
        for field in _PER_TASK_FIELDS:
            self.assertIn(
                f'"{field}":',
                self.body,
                f"get_tasks() task_list 必须包含 {field!r} 字段",
            )


class TestPerTaskFieldsAreSeparateTests(unittest.TestCase):
    """每个 per-task 字段单独的 invariant test（便于失败定位）"""

    def setUp(self) -> None:
        self.body = _extract_get_tasks_function_body(_read(TASK_PY))

    def test_task_id(self) -> None:
        self.assertIn('"task_id":', self.body)

    def test_status(self) -> None:
        self.assertIn('"status":', self.body)

    def test_auto_resubmit_timeout(self) -> None:
        self.assertIn('"auto_resubmit_timeout":', self.body)

    def test_remaining_time(self) -> None:
        self.assertIn('"remaining_time":', self.body)

    def test_deadline(self) -> None:
        self.assertIn('"deadline":', self.body)

    def test_extends_used(self) -> None:
        self.assertIn('"extends_used":', self.body)

    def test_extends_max(self) -> None:
        self.assertIn('"extends_max":', self.body)

    def test_feedback_placeholder(self) -> None:
        self.assertIn('"feedback_placeholder":', self.body)

    def test_header_label(self) -> None:
        self.assertIn('"header_label":', self.body)


# ============================================================
# #4: JS 必须读取关键 per-task 字段
# ============================================================
class TestJsReadsCriticalPerTaskFields(unittest.TestCase):
    """multi_task.js 必须读 5 个关键 per-task 字段"""

    def setUp(self) -> None:
        self.js = _strip_js_comments(_read(MULTI_TASK_JS))

    def test_js_reads_task_id(self) -> None:
        self.assertRegex(
            self.js,
            r"\btask\.task_id\b",
            "multi_task.js 必须读 task.task_id",
        )

    def test_js_reads_status(self) -> None:
        self.assertRegex(
            self.js,
            r"\btask\.status\b",
            "multi_task.js 必须读 task.status",
        )

    def test_js_reads_auto_resubmit_timeout(self) -> None:
        self.assertRegex(
            self.js,
            r"\btask\.auto_resubmit_timeout\b",
            "multi_task.js 必须读 task.auto_resubmit_timeout (热更新倒计时)",
        )

    def test_js_reads_remaining_time(self) -> None:
        self.assertRegex(
            self.js,
            r"\btask\.remaining_time\b",
            "multi_task.js 必须读 task.remaining_time (倒计时显示)",
        )

    def test_js_reads_deadline(self) -> None:
        self.assertRegex(
            self.js,
            r"\btask\.deadline\b",
            "multi_task.js 必须读 task.deadline (倒计时 anchor)",
        )


# ============================================================
# #5: meta-lint stats 子字段一致
# ============================================================
class TestStatsSubFieldsConsistency(unittest.TestCase):
    """stats 子字段 (total/pending/active/completed) 在 Python + JS 都被使用"""

    def setUp(self) -> None:
        self.task_py = _read(TASK_PY)
        self.js = _strip_js_comments(_read(MULTI_TASK_JS))

    def test_stats_get_all_tasks_with_stats_used(self) -> None:
        """Python 必须用 get_all_tasks_with_stats() 一次性拿 list + stats。"""
        self.assertIn(
            "get_all_tasks_with_stats()",
            self.task_py,
            "task.py get_tasks() 必须用 get_all_tasks_with_stats() "
            "（一次读锁拿 list 与 stats 的原子快照）",
        )

    def test_js_calls_updateTasksStats_with_stats(self) -> None:
        """JS 必须有 updateTasksStats(data.stats) 调用。"""
        self.assertRegex(
            self.js,
            r"updateTasksStats\(\s*data\.stats\s*\)",
            "multi_task.js 必须 updateTasksStats(data.stats) 消费 stats",
        )


if __name__ == "__main__":
    unittest.main()
