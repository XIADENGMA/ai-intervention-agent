"""全仓库 ``threading.RLock`` 使用位置必须与审查白名单一致。

新增 RLock 必须带 rationale 注释并更新 ``ALLOWED_RLOCK_SITES``.
``notification_manager`` 与 ``service_manager`` 禁止 RLock.

三层：位置集合匹配白名单；每处附近 5 行内有 reentry 注释；禁止模块无 RLock.
"""

from __future__ import annotations

import re
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parent.parent
SRC = REPO_ROOT / "src" / "ai_intervention_agent"


# 已审查的 RLock 使用白名单 (file_rel_path, line_substring)，5 处
# 任何变更必须经过 audit + 更新本列表 + 在源代码附近注释 rationale
ALLOWED_RLOCK_SITES = frozenset(
    {
        # (1) rw_lock.py: ReadWriteLock 内部 condition + RLock
        #     合理因为 condition 需要 reentry-safe lock
        ("rw_lock.py", "self._read_ready = threading.Condition"),
        # (2) config_manager.py: ConfigManager 实例延迟保存定时器
        #     合理因为定时器回调可能从持有锁的线程内触发
        ("config_manager.py", "self._lock = threading.RLock()"),
        # (3) web_ui.py: feedback timeout callback 注册锁
        #     合理因为 register_config_change_callback 可能 reentrant
        ("web_ui.py", "_FEEDBACK_TIMEOUT_CALLBACK_LOCK = threading.RLock()"),
        # (4) web_ui.py: WebFeedbackUI 共享状态保护
        #     合理因为 Flask threaded mode 下 polling + submission 并发
        ("web_ui.py", "self._state_lock = threading.RLock()"),
        # (5) web_ui_lease_keeper.py: LeaseKeeper 的租约状态锁
        #     合理因为 SIGTERM 处理函数在主线程调用 release()，
        #     而主线程可能正好在 keep() 里持有这把锁；普通锁会让进程卡在退出路径上
        ("web_ui_lease_keeper.py", "self._lock = threading.RLock()"),
    }
)

# notification_manager / service_manager 严禁 RLock
FORBIDDEN_MODULES = frozenset(
    {
        "notification_manager.py",
        "service_manager.py",
    }
)


def _enumerate_rlock_sites() -> set[tuple[str, str]]:
    """枚举 src 下所有 ``threading.RLock()`` 使用位置。

    Returns: set of (file_rel_path, full_line_stripped)
    """
    sites: set[tuple[str, str]] = set()
    for py in SRC.rglob("*.py"):
        text = py.read_text(encoding="utf-8")
        for m in re.finditer(r"^.*threading\.RLock\(\).*$", text, re.MULTILINE):
            line = m.group(0).strip()
            # 跳过纯 docstring / comment 引用（避免误报）
            stripped = line.lstrip()
            if stripped.startswith(("#", '"')):
                continue
            sites.add((py.name, line))
    return sites


class TestLayer1WhitelistMatch:
    """Layer 1: 全 codebase RLock 使用必须严格匹配已审查白名单。"""

    def test_no_unauthorized_rlock_usage(self):
        sites = _enumerate_rlock_sites()
        unauthorized: list[tuple[str, str]] = []

        for file_name, line in sites:
            # 任何 site 必须有至少一个白名单条目 substring match
            matched = False
            for allowed_file, allowed_substr in ALLOWED_RLOCK_SITES:
                if file_name == allowed_file and allowed_substr in line:
                    matched = True
                    break
            if not matched:
                unauthorized.append((file_name, line))

        assert not unauthorized, (
            "unauthorized threading.RLock() usage detected:\n"
            + "\n".join(f"  - {f}: {ln}" for f, ln in unauthorized)
            + "\n\n**Action**: (1) audit if RLock necessary or Lock + "
            "explicit order works; (2) document rationale in source "
            "comment; (3) add (file, substring) to ALLOWED_RLOCK_SITES "
            "in tests/test_feat_rlock_usage_contract_r330.py"
        )

    def test_all_whitelist_entries_still_exist(self, subtests):
        """白名单条目必须仍然在源代码中存在，防止陈旧白名单。"""
        for allowed_file, allowed_substr in sorted(ALLOWED_RLOCK_SITES):
            with subtests.test(file=allowed_file, substr=allowed_substr[:50]):
                py = SRC / allowed_file
                # 也允许嵌套子目录
                if not py.exists():
                    matches = list(SRC.rglob(allowed_file))
                    assert matches, f"file `{allowed_file}` not found"
                    py = matches[0]
                text = py.read_text(encoding="utf-8")
                assert allowed_substr in text, (
                    f"stale whitelist! `{allowed_file}` no longer "
                    f"contains `{allowed_substr}`. Remove from "
                    f"ALLOWED_RLOCK_SITES."
                )


class TestLayer2RationaleRequired:
    """Layer 2: 每个白名单位置在源代码同行末尾或附近 5 行内必须有
    ``#`` 注释说明 reentry 必要性。"""

    def test_each_rlock_site_has_nearby_comment(self, subtests):
        # 收集每个白名单条目所在文件内容
        for allowed_file, allowed_substr in sorted(ALLOWED_RLOCK_SITES):
            with subtests.test(file=allowed_file):
                matches = list(SRC.rglob(allowed_file))
                assert matches
                text = matches[0].read_text(encoding="utf-8")
                lines = text.splitlines()
                idx = next(
                    (i for i, ln in enumerate(lines) if allowed_substr in ln),
                    -1,
                )
                assert idx >= 0, f"cannot locate `{allowed_substr}` in {allowed_file}"

                # 检查同行末尾或前后 5 行内有 `#` 注释（排除 shebang / type）
                window_start = max(0, idx - 5)
                window_end = min(len(lines), idx + 6)
                comment_found = False
                for li in range(window_start, window_end):
                    line = lines[li]
                    # 找 inline comment 或 standalone comment
                    if "#" in line:
                        # 排除 type: ignore / noqa / shebang 等
                        comment_part = line[line.index("#") :]
                        if not any(
                            kw in comment_part for kw in ("type:", "noqa", "!/usr/bin")
                        ):
                            comment_found = True
                            break
                assert comment_found, (
                    f"RLock site `{allowed_substr}` in "
                    f"{allowed_file} (line {idx + 1}) lacks nearby (±5 lines) "
                    f"rationale comment. Add `# ...` explaining why "
                    f"reentry is necessary."
                )


class TestLayer3ForbiddenModules:
    """Layer 3: notification_manager / service_manager 严禁 RLock。"""

    def test_forbidden_modules_have_zero_rlock(self, subtests):
        for forbidden in sorted(FORBIDDEN_MODULES):
            with subtests.test(module=forbidden):
                matches = list(SRC.rglob(forbidden))
                assert matches, f"module `{forbidden}` not found"
                text = matches[0].read_text(encoding="utf-8")
                # Strip docstrings 防误报
                text_no_docs = re.sub(r'"""[\s\S]*?"""', "", text)
                rlock_uses = re.findall(r"threading\.RLock\(\)", text_no_docs)
                assert len(rlock_uses) == 0, (
                    f"forbidden module `{forbidden}` uses RLock "
                    f"{len(rlock_uses)} times! These modules must use "
                    f"threading.Lock + explicit acquisition order, NOT RLock "
                    f"(which hides lock-order bugs)."
                )
