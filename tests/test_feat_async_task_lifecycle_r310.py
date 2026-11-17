"""``server_feedback.py`` 里每个 ``asyncio.create_task`` 须在 ``finally`` 中 cancel，
并用 ``contextlib.suppress(asyncio.CancelledError)`` 包住 await。

当前 ``src/`` 共 3 处：SSE listener、poll fallback、``_client_keepalive`` 心跳。
新增 ``create_task`` 须沿用同一 cleanup，并更新本文件的 baseline 计数测试。
"""

from __future__ import annotations

import re
import unittest
from pathlib import Path

PROJECT_ROOT = Path(__file__).resolve().parent.parent
SRC = PROJECT_ROOT / "src" / "ai_intervention_agent"
SERVER_FEEDBACK = SRC / "server_feedback.py"


def _read(p: Path) -> str:
    return p.read_text(encoding="utf-8")


# sse_task / poll_task lifecycle
class TestAsyncioTaskLifecycle(unittest.TestCase):
    """server_feedback.py 中 2 个 asyncio.create_task 的 cleanup 必须存在"""

    def setUp(self) -> None:
        self.src = _read(SERVER_FEEDBACK)

    def test_sse_task_has_create_cancel_await(self) -> None:
        """``sse_task`` 必须有 create + cancel + await 三段。"""
        # create
        self.assertRegex(
            self.src,
            r"sse_task\s*=\s*asyncio\.create_task\(",
            "sse_task 必须由 asyncio.create_task() 创建",
        )
        # cancel
        self.assertRegex(
            self.src,
            r"sse_task\.cancel\(\)",
            "sse_task 必须有 .cancel() 调用 (finally 中)",
        )
        # await
        self.assertRegex(
            self.src,
            r"await sse_task",
            "sse_task 必须有 await (cancel 后等待真正结束, 防 task 泄漏)",
        )

    def test_poll_task_has_create_cancel_await(self) -> None:
        """``poll_task`` 必须有 create + cancel + await 三段。"""
        self.assertRegex(
            self.src,
            r"poll_task\s*=\s*asyncio\.create_task\(",
            "poll_task 必须由 asyncio.create_task() 创建",
        )
        self.assertRegex(
            self.src,
            r"poll_task\.cancel\(\)",
            "poll_task 必须有 .cancel() 调用",
        )
        self.assertRegex(
            self.src,
            r"await poll_task",
            "poll_task 必须有 await",
        )

    def test_cancel_and_await_in_same_finally_block(self) -> None:
        """``cancel()`` 和 ``await`` 必须在同一 ``finally:`` block 中 (close
        in time，不能 cancel 后散步)。"""
        # 找到 finally 块包含两个 cancel + 两个 await
        m = re.search(
            r"finally:[\s\S]{0,500}?sse_task\.cancel\(\)"
            r"[\s\S]{0,200}?poll_task\.cancel\(\)"
            r"[\s\S]{0,400}?await sse_task[\s\S]{0,200}?await poll_task",
            self.src,
        )
        self.assertIsNotNone(
            m,
            "cancel + await 必须在同一 finally 块中，按 sse → poll 顺序",
        )


# keepalive task lifecycle
class TestKeepaliveTaskLifecycle(unittest.TestCase):
    """``_client_keepalive`` 进度心跳 task 必须 cancel + await + suppress。"""

    def setUp(self) -> None:
        self.src = _read(SERVER_FEEDBACK)

    def test_keepalive_has_create_cancel_await(self) -> None:
        """``keepalive`` 必须有 create + cancel + await 三段。"""
        self.assertRegex(
            self.src,
            r"keepalive\s*=\s*asyncio\.create_task\(",
            "keepalive 必须由 asyncio.create_task() 创建",
        )
        self.assertRegex(
            self.src,
            r"keepalive\.cancel\(\)",
            "keepalive 必须有 .cancel() 调用 (finally 中)",
        )
        self.assertRegex(
            self.src,
            r"await keepalive",
            "keepalive 必须有 await (cancel 后等待真正结束, 防 task 泄漏)",
        )

    def test_keepalive_cancel_and_await_in_one_finally(self) -> None:
        """cancel 和被 suppress 包住的 await 必须在同一个 ``finally:`` 里，
        且 ``yield`` 之后的每条退出路径（返回 / 异常 / 取消）都会走到。"""
        m = re.search(
            r"try:\s*\n\s+yield\s*\n\s+finally:\s*\n\s+keepalive\.cancel\(\)\s*\n"
            r"\s+with contextlib\.suppress\(asyncio\.CancelledError\):\s*\n\s+"
            r"await keepalive",
            self.src,
        )
        self.assertIsNotNone(
            m,
            "try: yield / finally: keepalive.cancel() + "
            "with contextlib.suppress(asyncio.CancelledError): await keepalive",
        )


# suppress(CancelledError)
class TestSuppressCancelledError(unittest.TestCase):
    """cancel 之后的 await 必须用 contextlib.suppress 隔离 CancelledError"""

    def setUp(self) -> None:
        self.src = _read(SERVER_FEEDBACK)

    def test_await_wrapped_in_suppress_cancelled_error(self) -> None:
        """每个 ``await sse_task`` / ``await poll_task`` 前必须有
        ``with contextlib.suppress(asyncio.CancelledError):``。"""
        m = re.search(
            r"with contextlib\.suppress\(asyncio\.CancelledError\):\s*\n\s+"
            r"await sse_task",
            self.src,
        )
        self.assertIsNotNone(
            m,
            "await sse_task 必须包在 with contextlib.suppress("
            "asyncio.CancelledError) 中 (cancel 后 CancelledError 是预期, "
            "不应向上传播)",
        )
        m = re.search(
            r"with contextlib\.suppress\(asyncio\.CancelledError\):\s*\n\s+"
            r"await poll_task",
            self.src,
        )
        self.assertIsNotNone(
            m,
            "await poll_task 必须包在 with contextlib.suppress("
            "asyncio.CancelledError) 中",
        )

    def test_contextlib_imported(self) -> None:
        """``contextlib`` 必须 import（使用 suppress）。"""
        # multiline flag 让 ^ 匹配每行行首，而不仅是 string 起始
        m = re.search(
            r"^import contextlib\b|^from contextlib import",
            self.src,
            re.MULTILINE,
        )
        self.assertIsNotNone(
            m,
            "server_feedback.py 必须 import contextlib (used by suppress)",
        )


# create_task baseline count
class TestCreateTaskBaselineCount(unittest.TestCase):
    """``src/`` 内 ``asyncio.create_task`` 总数须与登记的 baseline 一致。"""

    def test_total_create_task_count_baseline(self) -> None:
        """``src/`` 内 ``asyncio.create_task`` 总数当前为 3。

        新增时必须实现 cancel + await + suppress，在本文件加 lifecycle 测试，并更新 baseline。
        """
        all_matches: list[tuple[str, int]] = []
        for py_file in SRC.rglob("*.py"):
            content = py_file.read_text(encoding="utf-8")
            count = len(re.findall(r"asyncio\.create_task\(", content))
            if count:
                all_matches.append((str(py_file.relative_to(PROJECT_ROOT)), count))

        total = sum(c for _, c in all_matches)
        self.assertEqual(
            total,
            3,
            f"全 src/ 中 asyncio.create_task 总数必须 = 3 "
            f"（2 个常驻 task + 1 个进度心跳）。当前找到 {total}: {all_matches}\n"
            f"如果新增了 create_task: ① 实现 cancel + await + suppress cleanup "
            f"② 把新 task 纳入本文件 baseline ③ 更新此 baseline 数字。",
        )


if __name__ == "__main__":
    unittest.main()
