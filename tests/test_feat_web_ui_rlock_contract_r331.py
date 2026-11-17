"""``web_ui.py`` 两处 RLock：一处因嵌套重入必需，一处为防御性选择。

锁住 rationale 注释、``web_ui_config_sync`` 中的重入证据、白名单一致、
以及 ``web_ui.py`` 内 RLock 计数为 2。
"""

from __future__ import annotations

import re
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parent.parent
SRC = REPO_ROOT / "src" / "ai_intervention_agent"
_WEB_UI_PY = SRC / "web_ui.py"
_WEB_UI_CONFIG_SYNC_PY = SRC / "web_ui_config_sync.py"


class TestLayer1RationaleAnchor:
    """两处 RLock 须有 RLock rationale 注释。"""

    def test_web_ui_py_exists(self):
        assert _WEB_UI_PY.is_file()

    def test_feedback_timeout_lock_has_r331_rationale(self):
        text = _WEB_UI_PY.read_text(encoding="utf-8")
        # 找 _FEEDBACK_TIMEOUT_CALLBACK_LOCK = threading.RLock() 位置
        idx = text.find("_FEEDBACK_TIMEOUT_CALLBACK_LOCK = threading.RLock()")
        assert idx >= 0, "_FEEDBACK_TIMEOUT_CALLBACK_LOCK not found"
        # 锁声明前须有 RLock rationale 注释
        preamble = text[:idx][-1500:]
        assert "RLock rationale" in preamble, (
            "_FEEDBACK_TIMEOUT_CALLBACK_LOCK lacks `RLock rationale` "
            "comment (must explain reentry chain explicitly)"
        )
        assert "self-deadlock" in preamble or "reentry" in preamble, (
            "rationale must mention `self-deadlock` or `reentry`"
        )

    def test_state_lock_has_r331_rationale(self):
        text = _WEB_UI_PY.read_text(encoding="utf-8")
        idx = text.find("self._state_lock = threading.RLock()")
        assert idx >= 0, "self._state_lock not found"
        preamble = text[:idx][-1500:]
        assert "RLock rationale" in preamble, (
            "self._state_lock lacks `RLock rationale` "
            "comment (must mark whether reentry is real or defensive)"
        )
        assert "防御" in preamble or "defensive" in preamble.lower(), (
            "rationale must mark _state_lock as 防御性/defensive"
        )


class TestLayer2ReentryChainProof:
    """``_FEEDBACK_TIMEOUT_CALLBACK_LOCK`` 须有可溯源的重入证据。"""

    def test_register_callback_holds_lock_when_recording_baseline(self):
        """注册函数在持锁的 with 内再次 with 同一把锁以记录基准，故须 RLock。"""
        text = _WEB_UI_CONFIG_SYNC_PY.read_text(encoding="utf-8")
        # 找 _ensure_feedback_timeout_hot_reload_callback_registered 函数体
        m = re.search(
            r"def\s+_ensure_feedback_timeout_hot_reload_callback_registered"
            r"\s*\(\s*\)[^:]*:\s*\n(?P<body>.*?)(?=\ndef\s+|\nclass\s+|\Z)",
            text,
            re.DOTALL,
        )
        assert m, "cannot find _ensure_*_callback_registered function"
        body = m.group("body")
        with_idx = body.find("_FEEDBACK_TIMEOUT_CALLBACK_LOCK")
        assert with_idx >= 0, "with block not found in register"
        # 注册路径只在锁内记录基准，不直接同步
        baseline_idx = body.find("_LAST_APPLIED_AUTO_RESUBMIT_TIMEOUT", with_idx)
        assert baseline_idx >= 0, (
            "register function must record the "
            "_LAST_APPLIED_AUTO_RESUBMIT_TIMEOUT baseline inside the "
            "`with _FEEDBACK_TIMEOUT_CALLBACK_LOCK:` block"
        )
        # 注册路径不得直接调用 ``_sync_existing_tasks_timeout_from_config``
        assert "            _sync_existing_tasks_timeout_from_config()" not in body, (
            "register function must NOT invoke "
            "_sync_existing_tasks_timeout_from_config() directly — "
            "registration is not a config change (ghost-submit root cause)"
        )

    def test_callback_function_acquires_same_lock(self):
        """同步函数单独持锁比较基准，不嵌套。"""
        text = _WEB_UI_CONFIG_SYNC_PY.read_text(encoding="utf-8")
        m = re.search(
            r"def\s+_sync_existing_tasks_timeout_from_config"
            r"\s*\(\s*\)[^:]*:\s*\n(?P<body>.*?)(?=\ndef\s+|\nclass\s+|\Z)",
            text,
            re.DOTALL,
        )
        assert m, "cannot find _sync_existing_tasks_* function"
        body = m.group("body")
        assert "_FEEDBACK_TIMEOUT_CALLBACK_LOCK" in body and "with" in body, (
            "_sync_existing_tasks_timeout_from_config must use "
            "`with _FEEDBACK_TIMEOUT_CALLBACK_LOCK:` to compare and record "
            "the baseline"
        )

    def test_reentry_chain_is_documented_in_source_comment(self):
        """``_FEEDBACK_TIMEOUT_CALLBACK_LOCK`` 的 rationale 必须显式提到
        ``web_ui_config_sync`` 里的函数名，不写行号 (使 reentry 可追溯，又不会
        随编辑过期)。"""
        text = _WEB_UI_PY.read_text(encoding="utf-8")
        idx = text.find("_FEEDBACK_TIMEOUT_CALLBACK_LOCK = threading.RLock()")
        assert idx >= 0
        preamble = text[:idx][-1500:]
        assert "web_ui_config_sync" in preamble, (
            "rationale must cite `web_ui_config_sync.py` (reentry "
            "chain source file) so future readers can trace the chain"
        )


class TestLayer3R330WhitelistConsistency:
    """两处 RLock 仍在 ``ALLOWED_RLOCK_SITES`` 白名单中。"""

    def test_both_locks_in_r330_whitelist(self):
        r330_test = REPO_ROOT / "tests" / "test_feat_rlock_usage_contract_r330.py"
        text = r330_test.read_text(encoding="utf-8")
        assert "_FEEDBACK_TIMEOUT_CALLBACK_LOCK = threading.RLock()" in text, (
            "ALLOWED_RLOCK_SITES whitelist must contain _FEEDBACK_TIMEOUT_CALLBACK_LOCK"
        )
        assert "self._state_lock = threading.RLock()" in text, (
            "ALLOWED_RLOCK_SITES whitelist must contain self._state_lock"
        )


class TestLayer4CountGuard:
    """Layer 4: ``web_ui.py`` 内 RLock 总数 == 2，新增必须 audit。"""

    def test_web_ui_py_rlock_count_exactly_2(self):
        text = _WEB_UI_PY.read_text(encoding="utf-8")
        text_no_docs = re.sub(r'"""[\s\S]*?"""', "", text)
        rlocks = re.findall(r"threading\.RLock\(\)", text_no_docs)
        assert len(rlocks) == 2, (
            f"web_ui.py RLock count drifted to {len(rlocks)}, "
            f"expected exactly 2. If you add a new RLock: justify reentry "
            f"necessity, document rationale, update ALLOWED_RLOCK_SITES "
            f"whitelist, and update this invariant."
        )
