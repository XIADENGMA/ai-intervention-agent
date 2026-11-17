"""Small read/write lock primitive for the task queue.

``config_manager`` re-exports the name for old imports; it does not use the lock.
"""

from __future__ import annotations

import threading
from collections.abc import Generator
from contextlib import contextmanager


class ReadWriteLock:
    """多读者并发、写者独占，基于 Condition + RLock 实现。"""

    def __init__(self) -> None:
        """初始化读写锁。"""

        # Condition.wait() 会先 release 再 re-acquire；reader 被 notify 唤醒后
        # 需要同线程 re-entry，因此底层必须是 RLock 而非 Lock。
        self._read_ready = threading.Condition(threading.RLock())
        self._readers = 0

    @contextmanager
    def read_lock(self) -> Generator[None, None, None]:
        """获取读锁（多读者并发，仅在写者持有锁时阻塞）。"""
        self._read_ready.acquire()
        try:
            self._readers += 1
        finally:
            self._read_ready.release()

        try:
            yield
        finally:
            self._read_ready.acquire()
            try:
                self._readers -= 1
                if self._readers == 0:
                    self._read_ready.notify_all()
            finally:
                self._read_ready.release()

    @contextmanager
    def write_lock(self) -> Generator[None, None, None]:
        """获取写锁（独占访问，等待所有读者退出）。"""
        self._read_ready.acquire()
        try:
            while self._readers > 0:
                self._read_ready.wait()
            yield
        finally:
            self._read_ready.release()
