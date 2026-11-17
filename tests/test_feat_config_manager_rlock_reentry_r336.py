"""``ConfigManager._lock`` 须为 ``threading.RLock``，写路径可重入。

``set`` / ``update`` 持锁调用 ``_save_config`` → ``_schedule_save`` 再次
``with self._lock``；读也会在持锁时调用 ``get``。普通 Lock 会自死锁。

五层检查：RLock 声明与 rationale、``set`` 内 save、``_schedule_save`` 内加锁、
白名单站点、单例 ``_lock`` 计数。
"""

from __future__ import annotations

import re
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parent.parent
SRC = REPO_ROOT / "src" / "ai_intervention_agent"
_CONFIG_MANAGER_PY = SRC / "config_manager.py"


class TestLayer1RationaleAnchor:
    """Layer 1：``RLock`` 声明，preamble 含 rationale 与 set / _save_config / _schedule_save。"""

    def test_config_manager_py_exists(self):
        assert _CONFIG_MANAGER_PY.is_file()

    def test_self_lock_declared_as_rlock(self):
        text = _CONFIG_MANAGER_PY.read_text(encoding="utf-8")
        assert "self._lock = threading.RLock()" in text, (
            "self._lock must be `threading.RLock()`"
        )

    def test_self_lock_has_r336_rationale(self):
        text = _CONFIG_MANAGER_PY.read_text(encoding="utf-8")
        idx = text.find("self._lock = threading.RLock()")
        assert idx >= 0
        preamble = text[:idx][-2000:]
        assert "RLock rationale" in preamble, (
            "self._lock lacks `RLock rationale` comment"
        )
        for func in ("set(", "_save_config", "_schedule_save"):
            assert func in preamble, (
                f"rationale must cite `{func}` (reentry chain function)"
            )


class TestLayer2ReentryChainProofExitSide:
    """Layer 2（出口侧）：``set`` 必须在 ``with self._lock:`` 块内调
    用 ``self._save_config()``（这是 reentry 触发地）。"""

    def test_set_calls_save_within_lock(self):
        text = _CONFIG_MANAGER_PY.read_text(encoding="utf-8")
        # `def set(` 必须区分 `def settings(` 之类，用边界匹配
        m = re.search(
            r"def\s+set\s*\(\s*self[^)]*\)[^:]*:\s*\n(?P<body>.*?)(?=\n    def\s+|\nclass\s+|\Z)",
            text,
            re.DOTALL,
        )
        assert m, "cannot extract ConfigManager.set() body"
        body = m.group("body")
        lock_idx = body.find("with self._lock:")
        assert lock_idx >= 0, "ConfigManager.set() must use `with self._lock:`"
        save_idx = body.find("self._save_config()", lock_idx)
        assert save_idx >= 0, (
            "ConfigManager.set() must call `self._save_config()` "
            "from within `with self._lock:` block (this is the reentry "
            "trigger that requires RLock)"
        )


class TestLayer3ReentryChainProofEntrySide:
    """Layer 3（入口侧）：``_schedule_save`` 必须用 ``with self._lock:`` (这
    是 reentry 发生地)。"""

    def test_schedule_save_acquires_self_lock(self):
        text = _CONFIG_MANAGER_PY.read_text(encoding="utf-8")
        m = re.search(
            r"def\s+_schedule_save\s*\([^)]*\)[^:]*:\s*\n(?P<body>.*?)(?=\n    def\s+|\nclass\s+|\Z)",
            text,
            re.DOTALL,
        )
        assert m, "cannot extract _schedule_save() body"
        body = m.group("body")
        assert "with self._lock:" in body, (
            "_schedule_save must use `with self._lock:` (this is "
            "the reentry site that makes RLock necessary). Same-thread "
            "set→_save_config→_schedule_save chain re-acquires lock "
            "here."
        )


class TestLayer4R330WhitelistConsistency:
    """Layer 4：``ConfigManager._lock`` 仍在 ``ALLOWED_RLOCK_SITES`` 白名单内。"""

    def test_self_lock_in_r330_whitelist(self):
        r330_test = REPO_ROOT / "tests" / "test_feat_rlock_usage_contract_r330.py"
        text = r330_test.read_text(encoding="utf-8")
        assert "self._lock = threading.RLock()" in text, (
            "RLock usage whitelist must contain `self._lock = threading.RLock()`"
        )


class TestLayer5LockCountGuard:
    """Layer 5: ``config_manager.py`` 内 ``self._lock = threading.RLock()``
    实例数 == 1。"""

    def test_config_manager_rlock_count_exactly_1(self):
        text = _CONFIG_MANAGER_PY.read_text(encoding="utf-8")
        text_no_docs = re.sub(r'"""[\s\S]*?"""', "", text)
        instances = re.findall(
            r"self\._lock\s*=\s*threading\.RLock\(\)",
            text_no_docs,
        )
        assert len(instances) == 1, (
            f"config_manager.py `self._lock = threading.RLock()` "
            f"count drifted to {len(instances)}, expected exactly 1. "
            f"If new ConfigManager subclass needs separate lock, justify "
            f"reentry necessity, document why, update the RLock whitelist, "
            f"and update this invariant."
        )
